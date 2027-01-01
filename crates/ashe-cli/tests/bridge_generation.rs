mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_PROJECT: AtomicUsize = AtomicUsize::new(0);

const RECIPE: &str = include_str!("fixtures/bridge_v1.toml");

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let id = NEXT_PROJECT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "ashe-bridge-generation-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(root.join("Sources")).expect("create test package");
        fs::write(
            root.join("Package.ashe"),
            "package \"Demo\" { version \"0.1.0\" }",
        )
        .expect("write package manifest");
        fs::write(root.join("Sources/main.ashe"), "fn main() { print(1) }")
            .expect("write Ashe source");
        fs::write(root.join("AsheBridge.toml"), RECIPE).expect("write bridge recipe");
        Self(root)
    }

    fn command(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ashe"))
            .args(args)
            .current_dir(&self.0)
            .output()
            .expect("run bridge CLI")
    }

    fn command_with_target(&self, args: &[&str], target: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ashe"))
            .args(args)
            .env("CARGO_BUILD_TARGET", target)
            .current_dir(&self.0)
            .output()
            .expect("run bridge CLI with configured Cargo target")
    }

    fn command_with_cargo_home(&self, args: &[&str], cargo_home: &Path) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ashe"))
            .args(args)
            .env("CARGO_HOME", cargo_home)
            .current_dir(&self.0)
            .output()
            .expect("run bridge CLI with isolated Cargo home")
    }

    fn command_with_path(&self, args: &[&str], path: &Path) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ashe"))
            .args(args)
            .env("PATH", path)
            .current_dir(&self.0)
            .output()
            .expect("run bridge CLI with isolated PATH")
    }

    fn build(&self, options: &[&str]) -> Output {
        let mut arguments = vec!["bridge", "build", "AsheBridge.toml"];
        arguments.extend_from_slice(options);
        self.command(&arguments)
    }

    fn build_with_target(&self, options: &[&str], target: &str) -> Output {
        let mut arguments = vec!["bridge", "build", "AsheBridge.toml"];
        arguments.extend_from_slice(options);
        self.command_with_target(&arguments, target)
    }

    fn generated_root(&self) -> PathBuf {
        let output = self.command(&["bridge", "plan", "AsheBridge.toml"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8(output.stdout).expect("planner output is UTF-8");
        let root = text
            .lines()
            .find_map(|line| line.strip_prefix("generated root: "))
            .expect("generated root is reported");
        PathBuf::from(root)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn assert_success(output: &Output, label: &str) {
    assert!(
        output.status.success(),
        "{label} failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn cargo_generates_locked_sidecar_and_typed_ashe_module_deterministically() {
    let project = Project::new();
    let first = project.build(&[]);
    assert_success(&first, "initial bridge build");

    let root = project.generated_root();
    let module = root.join("Sources/JSON.ashe");
    let metadata = root.join("Sources/JSON.asheffi");
    let manifest = root.join("Cargo.toml");
    let rust_source = root.join("src/lib.rs");
    let lockfile = root.join("Cargo.lock");
    assert!(root.join(".ashe-generated").is_file());
    assert!(module.is_file());
    assert!(metadata.is_file());
    assert!(manifest.is_file());
    assert!(rust_source.is_file());
    assert!(lockfile.is_file());

    let ashe = fs::read_to_string(&module).expect("read generated module");
    assert!(ashe.contains("public enum JsonError"));
    assert!(
        ashe.contains("public fn normalize(document: borrow String) throws JsonError -> String")
    );
    assert!(ashe.contains("throw JsonError.adapterFailure"));
    let metadata_text = fs::read_to_string(&metadata).expect("read generated metadata");
    assert!(metadata_text.contains("module JSON"));
    assert!(metadata_text.contains("function normalize"));
    assert!(metadata_text.contains("status 256 invalidJson"));
    assert!(metadata_text.contains("unknown adapterFailure"));
    assert!(!metadata_text.contains("adapter_normalize"));

    let cargo_manifest = fs::read_to_string(&manifest).expect("read generated Cargo.toml");
    assert!(cargo_manifest.contains("version = \"=1.0.157\""));
    assert!(cargo_manifest.contains("default-features = false"));
    assert!(cargo_manifest.contains("features = [\"std\"]"));
    assert!(cargo_manifest.contains("[workspace]\n"));
    assert!(!cargo_manifest.contains("path ="));
    let lock = fs::read_to_string(&lockfile).expect("read generated Cargo.lock");
    assert!(lock.contains("name = \"serde_json\"\nversion = \"1.0.157\""));
    assert!(
        sidecar_library(&root, false).is_file(),
        "Cargo cdylib exists"
    );

    let original = [module, metadata, manifest, rust_source, lockfile]
        .map(|path| fs::read(path).expect("read generated artifact"));
    let second = project.build(&["--locked", "--offline"]);
    assert_success(&second, "locked offline bridge rebuild");
    let generated = [
        root.join("Sources/JSON.ashe"),
        root.join("Sources/JSON.asheffi"),
        root.join("Cargo.toml"),
        root.join("src/lib.rs"),
        root.join("Cargo.lock"),
    ]
    .map(|path| fs::read(path).expect("reread generated artifact"));
    assert_eq!(generated, original);

    fs::write(root.join("Sources/JSON.ashe"), "user change\n")
        .expect("simulate user edit to generated source");
    let protected = project.build(&["--locked", "--offline"]);
    assert!(!protected.status.success());
    assert!(String::from_utf8_lossy(&protected.stderr).contains("refusing to overwrite it"));
    assert_eq!(
        fs::read_to_string(root.join("Sources/JSON.ashe")).unwrap(),
        "user change\n"
    );
}

fn sidecar_library(root: &Path, release: bool) -> PathBuf {
    sidecar_library_for_target(root, release, None)
}

fn sidecar_library_for_target(root: &Path, release: bool, target_triple: Option<&str>) -> PathBuf {
    let directory = if release { "release" } else { "debug" };
    let extension = if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    };
    let manifest = fs::read_to_string(root.join("Cargo.toml")).expect("read sidecar manifest");
    let crate_name = manifest
        .lines()
        .find_map(|line| line.strip_prefix("name = \"")?.strip_suffix('"'))
        .expect("generated crate name");
    let mut output = root.join("target");
    if let Some(target_triple) = target_triple {
        output.push(target_triple);
    }
    output
        .join(directory)
        .join(format!("lib{crate_name}.{extension}"))
}

fn host_target_triple() -> String {
    let output = Command::new("rustc")
        .arg("-vV")
        .output()
        .expect("query the active Rust host target");
    assert_success(&output, "query rustc host target");
    String::from_utf8(output.stdout)
        .expect("rustc -vV output is UTF-8")
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .expect("rustc reports its host triple")
        .to_owned()
}

#[test]
fn generated_sidecar_is_independent_of_an_enclosing_rust_workspace() {
    let project = Project::new();
    fs::write(
        project.0.join("Cargo.toml"),
        "[workspace]\nmembers = [\"rust-helper\"]\nresolver = \"3\"\n",
    )
    .expect("create parent Rust workspace");
    fs::create_dir_all(project.0.join("rust-helper/src")).expect("create Rust workspace member");
    fs::write(
        project.0.join("rust-helper/Cargo.toml"),
        "[package]\nname = \"rust-helper\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .expect("write Rust workspace member manifest");
    fs::write(project.0.join("rust-helper/src/main.rs"), "fn main() {}\n")
        .expect("write Rust workspace member source");

    let built = project.build(&[]);
    assert_success(&built, "build adapter in mixed Ashe/Rust workspace");
    let generated = project.generated_root();
    let cargo_manifest =
        fs::read_to_string(generated.join("Cargo.toml")).expect("read generated sidecar manifest");
    assert!(cargo_manifest.contains("[workspace]\n"));
    assert!(generated.join("Cargo.lock").is_file());
    assert!(sidecar_library(&generated, false).is_file());
    assert!(
        !project.0.join("Cargo.lock").exists(),
        "sidecar resolution must not write the enclosing workspace lockfile"
    );
}

#[test]
fn native_cargo_build_target_sidecar_is_found_and_linked() {
    let project = Project::new();
    let target = host_target_triple();
    let built = Command::new(env!("CARGO_BIN_EXE_ashe"))
        .args(["bridge", "build", "AsheBridge.toml"])
        .env("CARGO_BUILD_TARGET", &target)
        .current_dir(&project.0)
        .output()
        .expect("build sidecar with configured native Cargo target");
    assert_success(&built, "build sidecar with CARGO_BUILD_TARGET set to host");

    let generated = project.generated_root();
    let library = sidecar_library_for_target(&generated, false, Some(&target));
    assert!(library.is_file(), "sidecar is in target/<triple>/debug");
    let metadata = fs::read_to_string(generated.join("Sources/JSON.asheffi"))
        .expect("read generated adapter metadata");
    let symbol = metadata
        .lines()
        .find_map(|line| line.strip_prefix("symbol "))
        .expect("generated adapter symbol");
    let release_symbol = format!("{symbol}_release");
    let source = project.0.join("sidecar_link.c");
    fs::write(
        &source,
        format!(
            r#"#include <stdint.h>
#include <string.h>
extern int32_t {symbol}(const uint8_t *, uint64_t, uint8_t **, uint64_t *);
extern void {release_symbol}(uint8_t *, uint64_t);
int main(void) {{
    const uint8_t input[] = "null";
    uint8_t *output = 0;
    uint64_t length = 0;
    if ({symbol}(input, 4, &output, &length) != 0) return 1;
    if (output == 0 || length != 4 || memcmp(output, "null", 4) != 0) return 2;
    {release_symbol}(output, length);
    return 0;
}}
"#
        ),
    )
    .expect("write native sidecar link consumer");
    let executable = project.0.join("sidecar_link_consumer");
    let linked = Command::new("clang")
        .arg(&source)
        .arg(&library)
        .arg(format!(
            "-Wl,-rpath,{}",
            library.parent().unwrap().display()
        ))
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("link consumer against native-target sidecar");
    assert_success(&linked, "link native-target Rust sidecar");
    let run = Command::new(executable)
        .output()
        .expect("run native-target sidecar consumer");
    assert_success(&run, "run native-target sidecar consumer");
}

#[test]
fn locked_build_without_lockfile_fails_before_writing_generated_files() {
    let project = Project::new();
    let output = project.build(&["--locked"]);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("requires an existing generated Cargo.lock")
    );
    assert!(!project.0.join("Generated").exists());
}

#[test]
fn offline_lock_resolution_does_not_fall_back_to_network() {
    let project = Project::new();
    let cargo_home = project.0.join("isolated-cargo-home");
    fs::create_dir(&cargo_home).expect("create isolated Cargo home");
    let output = project.command_with_cargo_home(
        &["bridge", "build", "AsheBridge.toml", "--offline"],
        &cargo_home,
    );
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Cargo failed while resolving the generated sidecar lockfile"));
    assert!(!project.generated_root().join("Cargo.lock").exists());
}

#[test]
fn generation_refuses_conflicting_user_files_without_overwriting_them() {
    let project = Project::new();
    let root = project.generated_root();
    fs::create_dir_all(&root).expect("create conflicting generated path");
    let user_manifest = root.join("Cargo.toml");
    fs::write(&user_manifest, "user data\n").expect("write user-owned conflicting file");

    let output = project.build(&[]);
    assert!(!output.status.success());
    assert_eq!(fs::read_to_string(user_manifest).unwrap(), "user data\n");
    assert!(!root.join(".ashe-generated").exists());
}

#[cfg(unix)]
#[test]
fn generation_rejects_symlinked_generated_root_without_writing_outside_it() {
    use std::os::unix::fs::symlink;

    let project = Project::new();
    let outside = project.0.join("outside");
    fs::create_dir(&outside).expect("create external sentinel directory");
    symlink(&outside, project.0.join("Generated")).expect("symlink generated root");

    let output = project.build(&[]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("refusing symlink"));
    assert_eq!(fs::read_dir(outside).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn discovery_rejects_symlinked_directories_inside_the_generation() {
    use std::os::unix::fs::symlink;

    let project = Project::new();
    assert_success(&project.build(&[]), "build adapter");
    let generated = project.generated_root();
    let outside = project.0.with_extension("outside");
    let inside = project.0.join("moved-inside");
    for directory in ["Sources", "src"] {
        for destination in [&outside, &inside] {
            let path = generated.join(directory);
            fs::rename(&path, destination).expect("move generated directory");
            symlink(destination, &path).expect("symlink generated directory");

            for arguments in [&["check", "."][..], &["build", ".", "-o", "app"]] {
                let output = project.command(arguments);
                let stderr = String::from_utf8_lossy(&output.stderr);
                assert!(!output.status.success(), "{arguments:?} {directory}");
                assert!(stderr.contains("symlinks are forbidden"), "{stderr}");
            }

            fs::remove_file(&path).expect("remove symlink");
            fs::rename(destination, &path).expect("restore generated directory");
        }
    }

    // A symlink leading to the package is not part of the generated tree.
    let link = project.0.with_extension("link");
    symlink(&project.0, &link).expect("symlink package root");
    let link_argument = link.to_str().expect("UTF-8 path");
    let checked = project.command(&["check", link_argument]);
    let built = project.command(&["build", link_argument, "-o", "app"]);
    fs::remove_file(&link).expect("remove package root symlink");
    assert_success(&checked, "check through a symlinked package root");
    assert_success(&built, "build through a symlinked package root");
}

#[test]
fn real_ashe_package_imports_generated_json_and_links_the_cargo_sidecar() {
    let project = Project::new();
    let readme = common::markdown_file("README.md");
    fs::write(
        project.0.join("AsheBridge.toml"),
        readme_example(&readme, "serde-recipe"),
    )
    .expect("use the documented bridge recipe");
    fs::write(
        project.0.join("Package.ashe"),
        readme_example(&readme, "serde-package"),
    )
    .expect("use the documented Ashe package manifest");
    let target = host_target_triple();
    let generated = project.build_with_target(&[], &target);
    assert_success(&generated, "generate and compile serde_json adapter");
    let generated_manifest = fs::read_to_string(project.generated_root().join("Cargo.toml"))
        .expect("read generated Cargo dependency manifest");
    assert!(generated_manifest.contains(&readme_example(&readme, "serde-cargo-dependency")));

    fs::write(
        project.0.join("Sources/main.ashe"),
        readme_example(&readme, "serde-consumer"),
    )
    .expect("write the documented Ashe consumer");
    let documented = project.command_with_target(&["run", "."], &target);
    assert_success(&documented, "run the documented serde_json example");
    assert_eq!(
        documented.stdout,
        b"{\"a\":[1,2],\"b\":2}\nerror JsonError.invalidJson\n"
    );
    fs::remove_file(project.0.join("Package.lock"))
        .expect("remove lockfile written by the README consumer run");

    fs::write(
        project.0.join("Sources/main.ashe"),
        r#"import JSON
fn main() {
    do {
        print(try normalize("null"))
        print(try normalize("true"))
        print(try normalize("false"))
        print(try normalize("1e+2"))
        print(try normalize("\"hello\""))
        print(try normalize("[]"))
        print(try normalize("[1, true, null]"))
        print(try normalize("{}"))
        print(try normalize("{\"z\":1, \"a\":true}"))
        print(try normalize("{\"k\":1,\"k\":2}"))
        print(try normalize("1.2300"))
        print(try normalize("\"雪\""))
        print(try normalize("\"hello\\nworld\""))
        print(try normalize("\"\\u0000\""))
        do { print(try normalize("[")) }
        catch error { print(error) }
    } catch error { print(error) }
}
"#,
    )
    .expect("restore the broad serde_json integration cases");
    fs::write(
        project.0.join("Sources/Other.ashe"),
        r#"public enum JsonError { case unrelated }
public fn normalize(document: borrow String) throws JsonError -> String {
    throw JsonError.unrelated
}

"#,
    )
    .expect("write similarly named function and error enum in another module");

    let generated_root = project.generated_root();
    let module_before_check = fs::read(generated_root.join("Sources/JSON.ashe"))
        .expect("read generated source before check");
    let marker_before_check = fs::read(generated_root.join(".ashe-generated"))
        .expect("read generated marker before check");
    let fake_path = project.0.join("no-cargo");
    fs::create_dir(&fake_path).expect("create isolated PATH");
    let cargo_called = project.0.join("cargo-was-called");
    let fake_cargo = fake_path.join("cargo");
    fs::write(
        &fake_cargo,
        format!(
            "#!/bin/sh\nprintf called > '{}'\nexit 97\n",
            cargo_called.display()
        ),
    )
    .expect("write Cargo sentinel");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&fake_cargo, fs::Permissions::from_mode(0o755))
            .expect("make Cargo sentinel executable");
    }
    let check = project.command_with_path(&["check", "."], &fake_path);
    assert_success(&check, "read-only check of generated modules");
    assert!(!project.0.join("Package.lock").exists());
    assert!(!cargo_called.exists(), "ashe check must not execute Cargo");
    assert_eq!(
        fs::read(generated_root.join("Sources/JSON.ashe")).unwrap(),
        module_before_check
    );
    assert_eq!(
        fs::read(generated_root.join(".ashe-generated")).unwrap(),
        marker_before_check
    );

    let output = project.command_with_target(&["run", "."], &target);
    assert_success(&output, "run actual Ashe JSON consumer");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "null\ntrue\nfalse\n100.0\n\"hello\"\n[]\n[1,true,null]\n{}\n{\"a\":true,\"z\":1}\n{\"k\":2}\n1.23\n\"雪\"\n\"hello\\nworld\"\n\"\\u0000\"\nJsonError.invalidJson\n"
    );
    assert!(output.stderr.is_empty());

    let metadata = fs::read_to_string(generated_root.join("Sources/JSON.asheffi"))
        .expect("read generated ABI metadata");
    let symbol = metadata
        .lines()
        .find_map(|line| line.strip_prefix("symbol "))
        .expect("generated call symbol");
    let release_symbol = format!("{symbol}_release");
    let library = sidecar_library_for_target(&generated_root, false, Some(&target));
    let harness = project.0.join("adapter_contract.c");
    let c_source = format!(
        r#"#include <stdint.h>
#include <stdlib.h>
#include <string.h>
extern int32_t {symbol}(const uint8_t *, uint64_t, uint8_t **, uint64_t *);
extern void {release_symbol}(uint8_t *, uint64_t);
int main(void) {{
    uint8_t invalid_utf8[] = {{ 0xff }};
    uint8_t *output = (uint8_t *)1;
    uint64_t output_length = 99;
    if ({symbol}(NULL, 1, &output, &output_length) != 1 || output != NULL || output_length != 0) return 1;
    if ({symbol}(invalid_utf8, 1, &output, &output_length) != 2 || output != NULL || output_length != 0) return 2;
    const uint8_t malformed[] = {{ '[' }};
    if ({symbol}(malformed, 1, &output, &output_length) != 256 || output != NULL || output_length != 0) return 3;
    const uint8_t valid[] = "{{\"a\":1}}";
    if ({symbol}(valid, sizeof(valid) - 1, &output, &output_length) != 0) return 4;
    if (output == NULL || output_length != sizeof(valid) - 1 || memcmp(output, valid, output_length) != 0) return 5;
    {release_symbol}(output, output_length);
    {release_symbol}(NULL, 0);
    const uint8_t nul_json[] = "\"\\u0000\"";
    if ({symbol}(nul_json, sizeof(nul_json) - 1, &output, &output_length) != 0 || output_length != sizeof(nul_json) - 1) return 8;
    {release_symbol}(output, output_length);
    uint8_t *deep = malloc(1027);
    if (deep == NULL) return 9;
    memset(deep, '[', 513);
    deep[513] = '0';
    memset(deep + 514, ']', 513);
    if ({symbol}(deep, 1027, &output, &output_length) != 256 || output != NULL || output_length != 0) return 10;
    free(deep);
    uint8_t *at_limit = malloc(16777216);
    if (at_limit == NULL) return 11;
    memset(at_limit, 'a', 16777216);
    at_limit[0] = '"';
    at_limit[16777215] = '"';
    if ({symbol}(at_limit, 16777216, &output, &output_length) != 0 || output == NULL || output_length != 16777216) return 12;
    {release_symbol}(output, output_length);
    free(at_limit);
    const uint64_t expansion_length = 16777216;
    uint8_t *expansion = malloc(expansion_length);
    if (expansion == NULL) return 13;
    expansion[0] = '[';
    expansion[1] = '"';
    memset(expansion + 2, 'x', 16777207);
    expansion[16777209] = '"';
    expansion[16777210] = ',';
    memcpy(expansion + 16777211, "1e20]", 5);
    int32_t expansion_status = {symbol}(expansion, expansion_length, &output, &output_length);
    free(expansion);
    if (expansion_status != 3 || output != NULL || output_length != 0) return 14;
    output = (uint8_t *)1;
    output_length = 99;
    uint8_t *oversized = malloc(16777217);
    if (oversized == NULL) return 6;
    memset(oversized, ' ', 16777217);
    int32_t status = {symbol}(oversized, 16777217, &output, &output_length);
    free(oversized);
    if (status != 3 || output != NULL || output_length != 0) return 7;
    return 0;
}}
"#
    );
    fs::write(&harness, c_source).expect("write sidecar contract harness");
    let executable = project.0.join("adapter_contract");
    let clang = Command::new("clang")
        .arg(&harness)
        .arg(&library)
        .arg(format!(
            "-Wl,-rpath,{}",
            library.parent().unwrap().display()
        ))
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("run clang on sidecar contract harness");
    assert_success(&clang, "compile sidecar ABI contract harness");
    let contract = Command::new(executable)
        .output()
        .expect("run sidecar ABI contract harness");
    assert_success(&contract, "sidecar ABI contract");

    let sanitized_executable = project.0.join("adapter_contract_sanitized");
    let sanitized_compile = Command::new("clang")
        .arg("-fsanitize=address,undefined")
        .arg("-fno-omit-frame-pointer")
        .arg(&harness)
        .arg(&library)
        .arg(format!(
            "-Wl,-rpath,{}",
            library.parent().unwrap().display()
        ))
        .arg("-o")
        .arg(&sanitized_executable)
        .output()
        .expect("compile sanitized sidecar consumer");
    assert_success(&sanitized_compile, "compile sanitized sidecar consumer");
    let sanitized_run = Command::new(sanitized_executable)
        .env("ASAN_OPTIONS", common::asan_options())
        .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
        .output()
        .expect("run sanitized sidecar consumer");
    assert_success(&sanitized_run, "sanitized sidecar consumer");

    let probe_root = project.0.join("instrumented-sidecar");
    fs::create_dir_all(probe_root.join("src")).expect("create sidecar probe project");
    fs::copy(
        generated_root.join("Cargo.toml"),
        probe_root.join("Cargo.toml"),
    )
    .expect("copy generated Cargo manifest");
    fs::copy(
        generated_root.join("Cargo.lock"),
        probe_root.join("Cargo.lock"),
    )
    .expect("copy generated Cargo lockfile");
    let generated_rust = fs::read_to_string(generated_root.join("src/lib.rs"))
        .expect("read generated adapter source");
    let with_fault_probe = generated_rust
        .replacen(
            "#![deny(unsafe_op_in_unsafe_fn)]",
            r#"#![deny(unsafe_op_in_unsafe_fn)]
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
static FAIL_NEXT_ALLOCATION: AtomicBool = AtomicBool::new(false);
static RELEASE_CALLS: AtomicUsize = AtomicUsize::new(0);
struct FailOnceAllocator;
unsafe impl GlobalAlloc for FailOnceAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if FAIL_NEXT_ALLOCATION.swap(false, Ordering::Relaxed) { std::ptr::null_mut() }
        else { unsafe { System.alloc(layout) } }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) { unsafe { System.dealloc(pointer, layout) } }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if FAIL_NEXT_ALLOCATION.swap(false, Ordering::Relaxed) { std::ptr::null_mut() }
        else { unsafe { System.realloc(pointer, layout, size) } }
    }
}
#[global_allocator]
static ALLOCATOR: FailOnceAllocator = FailOnceAllocator;
#[unsafe(no_mangle)]
pub extern "C" fn test_fail_next_allocation() { FAIL_NEXT_ALLOCATION.store(true, Ordering::Relaxed); }
#[unsafe(no_mangle)]
pub extern "C" fn test_release_calls() -> usize { RELEASE_CALLS.load(Ordering::Relaxed) }
"#,
            1,
        )
        .replacen(
            "let value: serde_json::Value = serde_json::from_str(input).map_err(|_| STATUS_INVALID_JSON)?;",
            "if input == \"true\" { return Err(STATUS_ADAPTER_FAILURE); }\n    if input == \"false\" { panic!(\"test-only contained panic\"); }\n    let value: serde_json::Value = serde_json::from_str(input).map_err(|_| STATUS_INVALID_JSON)?;",
            1,
        )
        .replacen(
            "unsafe { drop(Box::from_raw(slice)) };",
            "RELEASE_CALLS.fetch_add(1, Ordering::Relaxed);\n    unsafe { drop(Box::from_raw(slice)) };",
            1,
        );
    assert_ne!(
        with_fault_probe, generated_rust,
        "fault probes must be inserted"
    );
    fs::write(probe_root.join("src/lib.rs"), with_fault_probe)
        .expect("write test-only fault-injection adapter");
    let probe_target = probe_root.join("target");
    let probe_build = Command::new("cargo")
        .args(["build", "--locked", "--offline", "--manifest-path"])
        .arg(probe_root.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(&probe_target)
        .output()
        .expect("build test-only fault-injection adapter");
    assert_success(&probe_build, "build test-only fault-injection adapter");
    let probe_library = sidecar_library(&probe_root, false);
    let fault_harness = project.0.join("adapter_fault_contract.c");
    fs::write(
        &fault_harness,
        format!(
            r#"#include <stdint.h>
#include <stddef.h>
extern int32_t {symbol}(const uint8_t *, uint64_t, uint8_t **, uint64_t *);
extern void {release_symbol}(uint8_t *, uint64_t);
extern void test_fail_next_allocation(void);
extern size_t test_release_calls(void);
int main(void) {{
    uint8_t *output = (uint8_t *)1;
    uint64_t length = 9;
    const uint8_t panic_input[] = "false";
    if ({symbol}(panic_input, 5, &output, &length) != 257 || output != NULL || length != 0) return 1;
    test_fail_next_allocation();
    const uint8_t allocation_input[] = "null";
    if ({symbol}(allocation_input, 4, &output, &length) != 257 || output != NULL || length != 0) return 2;
    if (test_release_calls() != 0) return 3;
    if ({symbol}(allocation_input, 4, &output, &length) != 0 || output == NULL || length != 4) return 4;
    {release_symbol}(output, length);
    if (test_release_calls() != 1) return 5;
    {release_symbol}(NULL, 0);
    if (test_release_calls() != 1) return 6;
    return 0;
}}
"#
        ),
    )
    .expect("write panic and allocation failure harness");
    let fault_executable = project.0.join("adapter_fault_contract");
    let fault_compile = Command::new("clang")
        .arg(&fault_harness)
        .arg(&probe_library)
        .arg(format!(
            "-Wl,-rpath,{}",
            probe_library.parent().unwrap().display()
        ))
        .arg("-o")
        .arg(&fault_executable)
        .output()
        .expect("compile panic and allocation failure harness");
    assert_success(
        &fault_compile,
        "compile panic and allocation failure harness",
    );
    let fault_result = Command::new(fault_executable)
        .output()
        .expect("run panic and allocation failure harness");
    assert_success(&fault_result, "panic and allocation failure containment");

    let consumer_library = sidecar_library_for_target(&generated_root, false, Some(&target));
    fs::copy(&probe_library, &consumer_library).expect("install test adapter for status mapping");
    fs::write(
        project.0.join("Sources/main.ashe"),
        r#"import JSON
fn main() {
    do { print(try normalize("true")) }
    catch error { print(error) }
}
"#,
    )
    .expect("write typed unknown-status consumer");
    let mapped = project.command_with_target(&["run", "."], &target);
    assert_success(&mapped, "map unknown adapter status to typed Ashe error");
    assert_eq!(
        String::from_utf8_lossy(&mapped.stdout),
        "JsonError.adapterFailure\n"
    );
}

#[test]
fn generated_module_conflict_is_reported_without_replacing_user_source() {
    let project = Project::new();
    assert_success(&project.build(&[]), "generate and compile sidecar");
    let user_module = project.0.join("Sources/JSON.ashe");
    fs::write(
        &user_module,
        "public fn userModule() -> Int { return 42 }\n",
    )
    .expect("write conflicting user module");
    let output = project.command(&["check", "."]);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("module"),
        "unexpected conflict diagnostic: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read_to_string(user_module).unwrap(),
        "public fn userModule() -> Int { return 42 }\n"
    );
}

#[test]
fn only_the_active_recipe_generation_is_imported_and_history_is_preserved() {
    let project = Project::new();
    fs::write(
        project.0.join("Sources/main.ashe"),
        r#"import JSON
fn main() {
    do { print(try normalize("null")) }
    catch error { print(error) }
}
"#,
    )
    .expect("write real Ashe consumer");

    let first_build = project.build(&[]);
    assert_success(&first_build, "build first JSON recipe generation");
    let first_root = project.generated_root();
    let old_marker =
        fs::read(first_root.join(".ashe-generated")).expect("read first generation marker");
    let old_lock = fs::read(first_root.join("Cargo.lock")).expect("read first generation lock");
    let old_manifest =
        fs::read(first_root.join("Cargo.toml")).expect("read first generation manifest");

    let active_source = project.command(&["run", "."]);
    assert_success(&active_source, "run consumer using the first generation");
    assert_eq!(String::from_utf8_lossy(&active_source.stdout), "null\n");

    let changed_recipe = RECIPE.replace(
        "max_payload_bytes = 16777216",
        "max_payload_bytes = 8388608",
    );
    fs::write(project.0.join("AsheBridge.toml"), changed_recipe)
        .expect("change active recipe without deleting previous output");
    let stale_only_check = project.command(&["check", "."]);
    assert!(!stale_only_check.status.success());
    assert!(
        String::from_utf8_lossy(&stale_only_check.stderr)
            .contains("generated bridge for the active recipe `JSON` is missing")
    );
    assert!(first_root.join(".ashe-generated").is_file());

    let second_build = project.build(&[]);
    assert_success(&second_build, "build changed JSON recipe generation");
    let second_root = project.generated_root();
    assert_ne!(
        first_root, second_root,
        "recipe identity selects a new path"
    );
    assert_eq!(
        fs::read(first_root.join(".ashe-generated")).unwrap(),
        old_marker
    );
    assert_eq!(fs::read(first_root.join("Cargo.lock")).unwrap(), old_lock);
    assert_eq!(
        fs::read(first_root.join("Cargo.toml")).unwrap(),
        old_manifest
    );
    assert!(second_root.join(".ashe-generated").is_file());

    let active_source = project.command(&["run", "."]);
    assert_success(
        &active_source,
        "run consumer using only the changed active generation",
    );
    assert_eq!(String::from_utf8_lossy(&active_source.stdout), "null\n");

    fs::remove_file(project.0.join("AsheBridge.toml")).expect("remove active recipe");
    let removed_recipe_check = project.command(&["check", "."]);
    assert!(!removed_recipe_check.status.success());
    assert!(String::from_utf8_lossy(&removed_recipe_check.stderr).contains("JSON"));
    assert!(first_root.join(".ashe-generated").is_file());
    assert!(second_root.join(".ashe-generated").is_file());
}

fn readme_example(readme: &str, marker: &str) -> String {
    let marker = format!("<!-- ashe-doc-example: {marker} -->");
    let after_marker = readme
        .split_once(&marker)
        .unwrap_or_else(|| panic!("README is missing example marker {marker}"))
        .1;
    let (_, after_fence) = after_marker
        .split_once('\n')
        .expect("README example marker has a following fence");
    let (fence, rest) = after_fence
        .split_once('\n')
        .expect("README example has a fence header");
    assert!(
        fence.starts_with("```"),
        "README marker points to a code fence"
    );
    rest.split_once("\n```")
        .expect("README code fence is closed")
        .0
        .to_owned()
}
