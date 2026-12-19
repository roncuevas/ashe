use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_PROJECT: AtomicUsize = AtomicUsize::new(0);

const RECIPE: &str = r#"
format = "ashe-bridge"
version = 1
module = "JsonTools"
max_payload_bytes = 16777216

[dependency]
crate = "serde_json"
version = "=1.0.157"
default_features = false
features = ["std"]

[operation]
recipe = "serde_json.value_compact.v1"
function = "compact"
argument = "source"
argument_type = "String"
ownership = "borrow"
result_type = "String"
throws = "DecodeError"

[errors]
invalid_argument = "badArgument"
invalid_utf8 = "badUtf8"
length_out_of_range = "tooLong"
invalid_json = "malformed"
adapter_failure = "adapterFault"
"#;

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

    fn command_with_cargo_home(&self, args: &[&str], cargo_home: &Path) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ashe"))
            .args(args)
            .env("CARGO_HOME", cargo_home)
            .current_dir(&self.0)
            .output()
            .expect("run bridge CLI with isolated Cargo home")
    }

    fn build(&self, options: &[&str]) -> Output {
        let mut arguments = vec!["bridge", "build", "AsheBridge.toml"];
        arguments.extend_from_slice(options);
        self.command(&arguments)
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
    let module = root.join("Sources/JsonTools.ashe");
    let metadata = root.join("Sources/JsonTools.asheffi");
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
    assert!(ashe.contains("public enum DecodeError"));
    assert!(ashe.contains("public fn compact(source: borrow String) throws DecodeError -> String"));
    assert!(ashe.contains("throw DecodeError.adapterFault"));
    let metadata_text = fs::read_to_string(&metadata).expect("read generated metadata");
    assert!(metadata_text.contains("function compact"));
    assert!(metadata_text.contains("status 256 malformed"));
    assert!(metadata_text.contains("unknown adapterFault"));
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
        root.join("Sources/JsonTools.ashe"),
        root.join("Sources/JsonTools.asheffi"),
        root.join("Cargo.toml"),
        root.join("src/lib.rs"),
        root.join("Cargo.lock"),
    ]
    .map(|path| fs::read(path).expect("reread generated artifact"));
    assert_eq!(generated, original);

    fs::write(root.join("Sources/JsonTools.ashe"), "user change\n")
        .expect("simulate user edit to generated source");
    let protected = project.build(&["--locked", "--offline"]);
    assert!(!protected.status.success());
    assert!(String::from_utf8_lossy(&protected.stderr).contains("refusing to overwrite it"));
    assert_eq!(
        fs::read_to_string(root.join("Sources/JsonTools.ashe")).unwrap(),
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
    let metadata = fs::read_to_string(generated.join("Sources/JsonTools.asheffi"))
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
