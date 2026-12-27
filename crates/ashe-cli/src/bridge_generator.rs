//! Materialization and Cargo build for the single approved v0.8-B recipe.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitCode};

use sha2::{Digest, Sha256};

use crate::bridge_recipe::{BridgeRecipe, GenerationPlan};

#[derive(Clone, Debug)]
pub(super) struct GeneratedBridgeModule {
    pub(super) module: String,
    pub(super) source: PathBuf,
    /// Contents of `source` and of its `.asheffi` file, as hashed.
    pub(super) source_bytes: Vec<u8>,
    pub(super) metadata_bytes: Vec<u8>,
    pub(super) root: PathBuf,
    pub(super) identity: String,
}

/// Discovers only generator-owned module trees whose source hashes still match
/// their marker. This is read-only so `ashe check` never invokes Cargo or writes.
pub(super) fn discover_generated_modules(
    package_root: &Path,
) -> Result<Vec<GeneratedBridgeModule>, String> {
    let recipe_path = package_root.join("AsheBridge.toml");
    match fs::symlink_metadata(&recipe_path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err("AsheBridge.toml must be a regular file".into());
        }
        Ok(_) => {}
        // Historical output is intentionally ignored when its source recipe is removed.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot inspect AsheBridge.toml: {error}")),
    }
    let recipe_source = fs::read_to_string(&recipe_path)
        .map_err(|error| format!("cannot read AsheBridge.toml: {error}"))?;
    let recipe_version = recipe_source
        .parse::<toml::Table>()
        .map_err(|error| format!("invalid AsheBridge.toml: {error}"))?
        .get("version")
        .and_then(toml::Value::as_integer)
        .ok_or_else(|| "AsheBridge.toml is missing an integer version".to_owned())?;
    if recipe_version == 2 {
        // C2 discovery emits an inventory only. There is no generated Ashe
        // module to resolve until the separately reviewed generation slice.
        crate::rust_api_recipe::RustApiRecipe::parse(&recipe_source)?;
        return Ok(Vec::new());
    }
    let recipe = BridgeRecipe::parse(&recipe_source).map_err(|error| error.to_string())?;
    let plan = recipe.plan();
    let missing = || {
        format!(
            "generated bridge for the active recipe `{}` is missing or incomplete; run `ashe bridge build AsheBridge.toml`",
            recipe.module
        )
    };

    for relative in [Path::new("Generated"), Path::new("Generated/AsheRust")] {
        let path = package_root.join(relative);
        let metadata = fs::symlink_metadata(&path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                missing()
            } else {
                format!("cannot inspect generated bridge directory: {error}")
            }
        })?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(format!("{} must be a regular directory", path.display()));
        }
    }
    let module_root = package_root.join("Generated/AsheRust").join(&recipe.module);
    let root = package_root.join(&plan.root);
    for path in [&module_root, &root] {
        let metadata = fs::symlink_metadata(path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                missing()
            } else {
                format!("cannot inspect active generated bridge directory: {error}")
            }
        })?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(format!("{} must be a regular directory", path.display()));
        }
    }

    let marker = root.join(".ashe-generated");
    let marker_metadata = fs::symlink_metadata(&marker).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            missing()
        } else {
            format!("cannot inspect generated module marker: {error}")
        }
    })?;
    if marker_metadata.file_type().is_symlink() || !marker_metadata.is_file() {
        return Err("generated module marker must be a regular file".into());
    }
    let marker_text = fs::read_to_string(&marker)
        .map_err(|error| format!("cannot read generated module marker: {error}"))?;
    let (marked_identity, hashes) = parse_generation_marker(&marker_text)?;
    if marked_identity != plan.identity {
        return Err("generated module marker identity does not match the active recipe".into());
    }
    let ashe_relative = PathBuf::from("Sources").join(format!("{}.ashe", recipe.module));
    let metadata_relative = PathBuf::from("Sources").join(format!("{}.asheffi", recipe.module));
    if hashes.len() != 4
        || !hashes.contains_key(&ashe_relative)
        || !hashes.contains_key(&metadata_relative)
        || !hashes.contains_key(Path::new("Cargo.toml"))
        || !hashes.contains_key(Path::new("src/lib.rs"))
    {
        return Err("generated module marker does not describe the expected files".into());
    }
    let mut verified = BTreeMap::new();
    for (relative, expected_hash) in &hashes {
        require_generated_file(&root, relative)?;
        let path = root.join(relative);
        let bytes = fs::read(&path)
            .map_err(|error| format!("cannot read generated file {}: {error}", path.display()))?;
        if sha256(&bytes) != *expected_hash {
            return Err(format!(
                "generated file {} does not match its marker",
                path.display()
            ));
        }
        verified.insert(relative, bytes);
    }

    let source_bytes = verified.remove(&ashe_relative).ok_or_else(missing)?;
    let metadata_bytes = verified.remove(&metadata_relative).ok_or_else(missing)?;

    Ok(vec![GeneratedBridgeModule {
        module: recipe.module,
        source: root.join(ashe_relative),
        source_bytes,
        metadata_bytes,
        root,
        identity: plan.identity,
    }])
}

/// Requires `relative` to name a regular file below `root` that is reached only
/// through regular directories: no component may be a symlink. Callers check
/// `root` and its ancestors themselves.
pub(super) fn require_generated_file(root: &Path, relative: &Path) -> Result<(), String> {
    let mut current = root.to_path_buf();
    let components = relative.components().collect::<Vec<_>>();
    for (index, component) in components.iter().enumerate() {
        let Component::Normal(component) = component else {
            return Err("generated file path is not normalized".into());
        };
        current.push(component);
        let metadata = fs::symlink_metadata(&current).map_err(|error| {
            format!(
                "cannot inspect generated path {}: {error}",
                current.display()
            )
        })?;
        if metadata.file_type().is_symlink()
            || if index + 1 == components.len() {
                !metadata.is_file()
            } else {
                !metadata.is_dir()
            }
        {
            return Err(format!(
                "generated path {} must contain only regular directories and files; symlinks are forbidden",
                current.display()
            ));
        }
    }
    Ok(())
}

fn parse_generation_marker(marker: &str) -> Result<(String, BTreeMap<PathBuf, String>), String> {
    let mut lines = marker.lines();
    if lines.next() != Some("ashe-generated 1") {
        return Err("unsupported generated module marker version".into());
    }
    let identity = lines
        .next()
        .and_then(|line| line.strip_prefix("identity "))
        .filter(|value| value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .ok_or_else(|| "generated module marker has an invalid identity".to_owned())?
        .to_owned();
    let mut files = BTreeMap::new();
    for line in lines {
        let mut fields = line.split_whitespace();
        if fields.next() != Some("file") {
            return Err("generated module marker contains an invalid entry".into());
        }
        let path = fields
            .next()
            .filter(|path| !path.is_empty())
            .ok_or_else(|| "generated module marker contains an invalid path".to_owned())?;
        let hash = fields
            .next()
            .filter(|hash| hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .ok_or_else(|| "generated module marker contains an invalid hash".to_owned())?;
        if fields.next().is_some() || files.insert(PathBuf::from(path), hash.to_owned()).is_some() {
            return Err("generated module marker contains a duplicate or malformed entry".into());
        }
    }
    Ok((identity, files))
}

#[derive(Clone, Copy, Debug, Default)]
struct BuildOptions {
    locked: bool,
    offline: bool,
    release: bool,
}

pub(super) fn run_build(arguments: &[OsString]) -> ExitCode {
    let (recipe_argument, options) = match parse_arguments(arguments) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("ashe bridge build: {message}");
            eprintln!(
                "usage: ashe bridge build <AsheBridge.toml> [--locked] [--offline] [--release]"
            );
            return ExitCode::from(2);
        }
    };
    let recipe_path = PathBuf::from(recipe_argument);
    let (package_root, recipe) = match read_recipe(&recipe_path) {
        Ok(recipe) => recipe,
        Err(message) => {
            eprintln!("ashe bridge build: {message}");
            return ExitCode::FAILURE;
        }
    };
    let plan = recipe.plan();
    let generated_root = package_root.join(&plan.root);
    if options.locked && !is_regular_file(&generated_root.join("Cargo.lock")) {
        eprintln!("ashe bridge build: --locked requires an existing generated Cargo.lock");
        return ExitCode::FAILURE;
    }
    let rendered = render_files(&recipe, &plan);
    if let Err(message) = ensure_generated_files(&package_root, &generated_root, &plan, &rendered) {
        eprintln!("ashe bridge build: {message}");
        return ExitCode::FAILURE;
    }
    if let Err(message) = compile_sidecar(&generated_root, &plan, options) {
        eprintln!("ashe bridge build: {message}");
        return ExitCode::FAILURE;
    }
    println!(
        "Generated and built {} adapter at {}",
        recipe.module,
        generated_root.display()
    );
    ExitCode::SUCCESS
}

fn parse_arguments(arguments: &[OsString]) -> Result<(&std::ffi::OsStr, BuildOptions), String> {
    let Some(recipe) = arguments.first() else {
        return Err("missing recipe path".into());
    };
    let mut options = BuildOptions::default();
    for argument in &arguments[1..] {
        let Some(argument) = argument.to_str() else {
            return Err("options must be UTF-8".into());
        };
        let slot = match argument {
            "--locked" => &mut options.locked,
            "--offline" => &mut options.offline,
            "--release" => &mut options.release,
            _ => return Err(format!("unknown option `{argument}`")),
        };
        if *slot {
            return Err(format!("option `{argument}` was supplied more than once"));
        }
        *slot = true;
    }
    Ok((recipe.as_os_str(), options))
}

fn read_recipe(recipe_path: &Path) -> Result<(PathBuf, BridgeRecipe), String> {
    let filename = recipe_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "recipe path must end in `AsheBridge.toml`".to_owned())?;
    if filename != "AsheBridge.toml" {
        return Err("recipe path must end in `AsheBridge.toml`".into());
    }
    let metadata = fs::symlink_metadata(recipe_path)
        .map_err(|error| format!("cannot inspect {}: {error}", recipe_path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("AsheBridge.toml must be a regular file, not a symlink".into());
    }
    let recipe_path = fs::canonicalize(recipe_path)
        .map_err(|error| format!("cannot resolve recipe path: {error}"))?;
    let package_root = recipe_path
        .parent()
        .ok_or_else(|| "AsheBridge.toml must be in an Ashe package root".to_owned())?;
    let package_manifest = package_root.join("Package.ashe");
    let package_metadata = fs::symlink_metadata(&package_manifest).map_err(|_| {
        "AsheBridge.toml must be in an Ashe package root containing Package.ashe".to_owned()
    })?;
    if package_metadata.file_type().is_symlink() || !package_metadata.is_file() {
        return Err("Package.ashe must be a regular file".into());
    }
    let source = fs::read_to_string(&recipe_path)
        .map_err(|error| format!("cannot read {}: {error}", recipe_path.display()))?;
    let recipe = BridgeRecipe::parse(&source).map_err(|error| error.to_string())?;
    Ok((package_root.to_path_buf(), recipe))
}

fn render_files(recipe: &BridgeRecipe, plan: &GenerationPlan) -> BTreeMap<PathBuf, Vec<u8>> {
    let library_name = library_name(&plan.identity);
    let symbol = format!("ashe_bridge_{}_{}", &plan.identity[..24], recipe.function);
    let error = &recipe.errors;
    let ashe_source = format!(
        "public enum {} {{\n    case {}\n    case {}\n    case {}\n    case {}\n    case {}\n}}\n\npublic fn {}({}: borrow String) throws {} -> String {{\n    throw {}.{}\n}}\n",
        recipe.throws,
        error.invalid_argument,
        error.invalid_utf8,
        error.length_out_of_range,
        error.invalid_json,
        error.adapter_failure,
        recipe.function,
        recipe.argument,
        recipe.throws,
        recipe.throws,
        error.adapter_failure,
    );
    let ashe_metadata = format!(
        "ashe-string-adapter 1\nmodule {}\nfunction {}\nsymbol {}\nlibrary {}\nthrows {}\nstatus 1 {}\nstatus 2 {}\nstatus 3 {}\nstatus 256 {}\nunknown {}\n",
        recipe.module,
        recipe.function,
        symbol,
        library_name,
        recipe.throws,
        error.invalid_argument,
        error.invalid_utf8,
        error.length_out_of_range,
        error.invalid_json,
        error.adapter_failure,
    );
    let cargo_manifest = format!(
        "[package]\nname = \"{library_name}\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n[lib]\nname = \"{library_name}\"\ncrate-type = [\"cdylib\"]\n\n[dependencies]\nserde_json = {{ version = \"{}\", default-features = false, features = [\"std\"] }}\n\n[workspace]\n",
        recipe.serde_json_version,
    );
    let rust_source = render_rust_adapter(recipe, &symbol);
    let mut files = BTreeMap::new();
    files.insert(
        PathBuf::from("Sources").join(format!("{}.ashe", recipe.module)),
        ashe_source.into_bytes(),
    );
    files.insert(
        PathBuf::from("Sources").join(format!("{}.asheffi", recipe.module)),
        ashe_metadata.into_bytes(),
    );
    files.insert(PathBuf::from("Cargo.toml"), cargo_manifest.into_bytes());
    files.insert(PathBuf::from("src/lib.rs"), rust_source.into_bytes());
    files
}

fn render_rust_adapter(recipe: &BridgeRecipe, symbol: &str) -> String {
    let release_symbol = format!("{symbol}_release");
    format!(
        r#"#![deny(unsafe_op_in_unsafe_fn)]

use std::{{
    io::{{self, Write}},
    panic::{{catch_unwind, AssertUnwindSafe}},
    ptr,
    slice,
    str,
}};

const STATUS_OK: i32 = 0;
const STATUS_INVALID_ARGUMENT: i32 = 1;
const STATUS_INVALID_UTF8: i32 = 2;
const STATUS_LENGTH_OUT_OF_RANGE: i32 = 3;
const STATUS_INVALID_JSON: i32 = 256;
const STATUS_ADAPTER_FAILURE: i32 = 257;
const MAX_PAYLOAD_BYTES: usize = {max_payload};

struct BoundedWriter {{
    bytes: Vec<u8>,
    too_large: bool,
}}

impl Write for BoundedWriter {{
    fn write(&mut self, input: &[u8]) -> io::Result<usize> {{
        let Some(new_length) = self.bytes.len().checked_add(input.len()) else {{
            self.too_large = true;
            return Err(io::Error::other("JSON output length overflow"));
        }};
        if new_length > MAX_PAYLOAD_BYTES {{
            self.too_large = true;
            return Err(io::Error::other("JSON output exceeds configured limit"));
        }}
        if self.bytes.try_reserve(input.len()).is_err() {{
            return Err(io::Error::other("JSON output allocation failed"));
        }}
        self.bytes.extend_from_slice(input);
        Ok(input.len())
    }}

    fn flush(&mut self) -> io::Result<()> {{
        Ok(())
    }}
}}

fn normalize(input_data: *const u8, input_length: u64) -> Result<Vec<u8>, i32> {{
    if input_length > MAX_PAYLOAD_BYTES as u64 {{
        return Err(STATUS_LENGTH_OUT_OF_RANGE);
    }}
    if input_length != 0 && input_data.is_null() {{
        return Err(STATUS_INVALID_ARGUMENT);
    }}
    let length = usize::try_from(input_length).map_err(|_| STATUS_LENGTH_OUT_OF_RANGE)?;
    let input_bytes: &[u8] = if length == 0 {{
        &[]
    }} else {{
        // SAFETY: the ABI caller must provide `length` readable bytes for this call.
        unsafe {{ slice::from_raw_parts(input_data, length) }}
    }};
    let input = str::from_utf8(input_bytes).map_err(|_| STATUS_INVALID_UTF8)?;
    let value: serde_json::Value = serde_json::from_str(input).map_err(|_| STATUS_INVALID_JSON)?;
    let mut writer = BoundedWriter {{
        bytes: Vec::new(),
        too_large: false,
    }};
    if serde_json::to_writer(&mut writer, &value).is_err() {{
        return Err(if writer.too_large {{ STATUS_LENGTH_OUT_OF_RANGE }} else {{ STATUS_ADAPTER_FAILURE }});
    }}
    Ok(writer.bytes)
}}

/// Synchronous String adapter. Input is borrowed only for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn {symbol}(
    input_data: *const u8,
    input_length: u64,
    output_data: *mut *mut u8,
    output_length: *mut u64,
) -> i32 {{
    if !output_data.is_null() {{
        // SAFETY: a non-null output slot is required to be aligned and writable by the ABI caller.
        unsafe {{ *output_data = ptr::null_mut() }};
    }}
    if !output_length.is_null() {{
        // SAFETY: a non-null output slot is required to be aligned and writable by the ABI caller.
        unsafe {{ *output_length = 0 }};
    }}
    if output_data.is_null() || output_length.is_null() {{
        return STATUS_INVALID_ARGUMENT;
    }}

    let result = catch_unwind(AssertUnwindSafe(|| {{
        let output = normalize(input_data, input_length)?;
        if output.is_empty() {{
            return Ok(None);
        }}
        let length = u64::try_from(output.len()).map_err(|_| STATUS_LENGTH_OUT_OF_RANGE)?;
        let data = Box::into_raw(output.into_boxed_slice()) as *mut u8;
        Ok(Some((data, length)))
    }}));
    match result {{
        Ok(Ok(Some((data, length)))) => {{
            // SAFETY: these are the valid output slots checked above and initialized before work began.
            unsafe {{
                *output_data = data;
                *output_length = length;
            }}
            STATUS_OK
        }}
        Ok(Ok(None)) => STATUS_OK,
        Ok(Err(status)) => status,
        Err(_) => STATUS_ADAPTER_FAILURE,
    }}
}}

/// Releases exactly one nonempty buffer returned by `{symbol}`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn {release_symbol}(data: *mut u8, length: u64) {{
    if data.is_null() && length == 0 {{
        return;
    }}
    if data.is_null() || length == 0 || length > isize::MAX as u64 {{
        return;
    }}
    let Ok(length) = usize::try_from(length) else {{
        return;
    }};
    let slice = ptr::slice_from_raw_parts_mut(data, length);
    // SAFETY: this exact pointer/length pair is returned by `{symbol}` from `Box<[u8]>`.
    // The caller must release each returned buffer once and must not pass foreign allocations.
    unsafe {{ drop(Box::from_raw(slice)) }};
}}
"#,
        max_payload = recipe.max_payload_bytes,
    )
}

fn library_name(identity: &str) -> String {
    format!("ashe_rust_adapter_{}", &identity[..24])
}

fn render_marker(identity: &str, files: &BTreeMap<PathBuf, Vec<u8>>) -> String {
    let mut marker = format!("ashe-generated 1\nidentity {identity}\n");
    for (path, bytes) in files {
        marker.push_str(&format!(
            "file {} {}\n",
            portable_relative(path),
            sha256(bytes)
        ));
    }
    marker
}

fn ensure_generated_files(
    package_root: &Path,
    generated_root: &Path,
    plan: &GenerationPlan,
    files: &BTreeMap<PathBuf, Vec<u8>>,
) -> Result<(), String> {
    ensure_relative_directory_chain(package_root, &plan.root)?;
    ensure_relative_directory_chain(package_root, &plan.root.join("Sources"))?;
    ensure_relative_directory_chain(package_root, &plan.root.join("src"))?;

    validate_root_entries(generated_root)?;
    let marker_path = generated_root.join(".ashe-generated");
    let marker = render_marker(&plan.identity, files);
    match fs::symlink_metadata(&marker_path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err("generated ownership marker is not a regular file".into());
            }
            let existing = fs::read_to_string(&marker_path)
                .map_err(|error| format!("cannot read generated ownership marker: {error}"))?;
            if existing != marker {
                return Err(
                    "generated ownership marker does not match the validated recipe".into(),
                );
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            for unowned in ["Cargo.lock", "target"] {
                if fs::symlink_metadata(generated_root.join(unowned)).is_ok() {
                    return Err(format!(
                        "refusing unowned `{unowned}` in generated directory"
                    ));
                }
            }
        }
        Err(error) => {
            return Err(format!(
                "cannot inspect generated ownership marker: {error}"
            ));
        }
    }

    for (relative, contents) in files {
        if relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err(format!(
                "generated path `{}` is invalid",
                relative.display()
            ));
        }
        let path = generated_root.join(relative);
        match fs::symlink_metadata(&path) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() || !metadata.is_file() {
                    return Err(format!(
                        "refusing to replace non-regular generated path {}",
                        path.display()
                    ));
                }
                let current = fs::read(&path)
                    .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
                if current != *contents {
                    return Err(format!(
                        "generated file {} was modified; refusing to overwrite it",
                        path.display()
                    ));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                write_new_file(&path, contents)?;
            }
            Err(error) => return Err(format!("cannot inspect {}: {error}", path.display())),
        }
    }

    match fs::symlink_metadata(&marker_path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err("generated ownership marker is not a regular file".into());
            }
            let existing = fs::read_to_string(&marker_path)
                .map_err(|error| format!("cannot read generated ownership marker: {error}"))?;
            if existing != marker {
                return Err(
                    "generated ownership marker does not match the validated recipe".into(),
                );
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            write_new_file(&marker_path, marker.as_bytes())?;
        }
        Err(error) => {
            return Err(format!(
                "cannot inspect generated ownership marker: {error}"
            ));
        }
    }
    validate_generated_files(generated_root, files, &marker)?;
    Ok(())
}

fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && !metadata.file_type().is_symlink())
}

fn ensure_relative_directory_chain(root: &Path, relative: &Path) -> Result<(), String> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(component) = component else {
            return Err(format!(
                "generated directory `{}` is not relative and normalized",
                relative.display()
            ));
        };
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err(format!(
                    "refusing symlink or non-directory generated path {}",
                    current.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                match fs::create_dir(&current) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                        let metadata = fs::symlink_metadata(&current).map_err(|error| {
                            format!(
                                "cannot inspect generated directory {}: {error}",
                                current.display()
                            )
                        })?;
                        if metadata.file_type().is_symlink() || !metadata.is_dir() {
                            return Err(format!(
                                "refusing symlink or non-directory generated path {}",
                                current.display()
                            ));
                        }
                    }
                    Err(error) => {
                        return Err(format!(
                            "cannot create generated directory {}: {error}",
                            current.display()
                        ));
                    }
                }
            }
            Err(error) => {
                return Err(format!(
                    "cannot inspect generated directory {}: {error}",
                    current.display()
                ));
            }
        }
    }
    Ok(())
}

fn validate_root_entries(root: &Path) -> Result<(), String> {
    let allowed = BTreeSet::from([
        ".ashe-generated",
        "Cargo.lock",
        "Cargo.toml",
        "Sources",
        "src",
        "target",
    ]);
    for entry in fs::read_dir(root)
        .map_err(|error| format!("cannot inspect generated directory: {error}"))?
    {
        let entry =
            entry.map_err(|error| format!("cannot inspect generated directory entry: {error}"))?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            return Err("generated directory contains a non-UTF-8 path".into());
        };
        if !allowed.contains(name) {
            return Err(format!("unexpected file in generated directory: `{name}`"));
        }
        let metadata = fs::symlink_metadata(entry.path()).map_err(|error| {
            format!(
                "cannot inspect generated path {}: {error}",
                entry.path().display()
            )
        })?;
        if metadata.file_type().is_symlink() {
            return Err(format!(
                "refusing symlink in generated directory: {}",
                entry.path().display()
            ));
        }
    }
    Ok(())
}

fn validate_generated_files(
    root: &Path,
    files: &BTreeMap<PathBuf, Vec<u8>>,
    marker: &str,
) -> Result<(), String> {
    let sources = root.join("Sources");
    let source_names = files
        .keys()
        .filter_map(|path| path.strip_prefix("Sources").ok())
        .map(Path::to_path_buf)
        .collect::<BTreeSet<_>>();
    validate_directory_entries(&sources, &source_names)?;

    let rust_source = root.join("src");
    let rust_names = files
        .keys()
        .filter_map(|path| path.strip_prefix("src").ok())
        .map(Path::to_path_buf)
        .collect::<BTreeSet<_>>();
    validate_directory_entries(&rust_source, &rust_names)?;

    let actual_marker = fs::read_to_string(root.join(".ashe-generated"))
        .map_err(|error| format!("cannot read generated ownership marker: {error}"))?;
    if actual_marker != marker {
        return Err("generated ownership marker does not match generated files".into());
    }
    Ok(())
}

fn validate_directory_entries(
    directory: &Path,
    expected: &BTreeSet<PathBuf>,
) -> Result<(), String> {
    let mut actual = BTreeSet::new();
    for entry in fs::read_dir(directory)
        .map_err(|error| format!("cannot inspect {}: {error}", directory.display()))?
    {
        let entry = entry.map_err(|error| format!("cannot inspect generated entry: {error}"))?;
        let metadata = fs::symlink_metadata(entry.path())
            .map_err(|error| format!("cannot inspect {}: {error}", entry.path().display()))?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(format!("unexpected non-file in {}", directory.display()));
        }
        actual.insert(PathBuf::from(entry.file_name()));
    }
    if &actual != expected {
        return Err(format!(
            "unexpected or missing generated files in {}",
            directory.display()
        ));
    }
    Ok(())
}

fn write_new_file(path: &Path, contents: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("cannot create generated file {}: {error}", path.display()))?;
    file.write_all(contents)
        .map_err(|error| format!("cannot write generated file {}: {error}", path.display()))?;
    file.sync_all()
        .map_err(|error| format!("cannot sync generated file {}: {error}", path.display()))
}

fn compile_sidecar(
    root: &Path,
    plan: &GenerationPlan,
    options: BuildOptions,
) -> Result<(), String> {
    let cargo_target = configured_cargo_target()?;
    let lockfile = root.join("Cargo.lock");
    let lockfile_exists = match fs::symlink_metadata(&lockfile) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err("Cargo.lock must be a regular file".into());
        }
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return Err(format!("cannot inspect Cargo.lock: {error}")),
    };
    if options.locked && !lockfile_exists {
        return Err("--locked requires an existing generated Cargo.lock".into());
    }

    let manifest = root.join("Cargo.toml");
    if !lockfile_exists {
        let mut command = Command::new("cargo");
        command
            .args(["generate-lockfile", "--manifest-path"])
            .arg(&manifest)
            .current_dir(root);
        if options.offline {
            command.arg("--offline");
        }
        run_cargo(command, "resolving the generated sidecar lockfile")?;
        let metadata = fs::symlink_metadata(&lockfile)
            .map_err(|error| format!("Cargo did not create Cargo.lock: {error}"))?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err("Cargo.lock created by Cargo is not a regular file".into());
        }
    }

    let target = root.join("target");
    ensure_relative_directory_chain(root, Path::new("target"))?;
    reject_symlinks_recursively(&target)?;
    let target_metadata = fs::symlink_metadata(&target)
        .map_err(|error| format!("cannot inspect Cargo target directory: {error}"))?;
    if target_metadata.file_type().is_symlink() || !target_metadata.is_dir() {
        return Err("Cargo target path must be a regular directory".into());
    }
    let mut command = Command::new("cargo");
    command
        .args(["build", "--manifest-path"])
        .arg(&manifest)
        .arg("--locked")
        .arg("--target-dir")
        .arg(&target)
        .current_dir(root);
    if let Some(target_triple) = &cargo_target {
        command.arg("--target").arg(target_triple);
    }
    if options.release {
        command.arg("--release");
    }
    if options.offline {
        command.arg("--offline");
    }
    run_cargo(command, "building the generated Rust sidecar")?;

    let artifact = sidecar_library_path(root, plan, options.release, cargo_target.as_deref());
    let metadata = fs::symlink_metadata(&artifact).map_err(|error| {
        format!(
            "Cargo succeeded but did not produce {}: {error}",
            artifact.display()
        )
    })?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!(
            "Cargo output {} is not a regular file",
            artifact.display()
        ));
    }
    Ok(())
}

pub(super) fn configured_cargo_target() -> Result<Option<String>, String> {
    let Some(value) = std::env::var_os("CARGO_BUILD_TARGET") else {
        return Ok(None);
    };
    let target = value
        .into_string()
        .map_err(|_| "CARGO_BUILD_TARGET must be a UTF-8 target triple".to_owned())?;
    if target.is_empty()
        || !target
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(
            "CARGO_BUILD_TARGET must be a target triple; custom target specification paths are not supported for generated sidecars".into(),
        );
    }
    Ok(Some(target))
}

fn sidecar_library_path(
    root: &Path,
    plan: &GenerationPlan,
    release: bool,
    target_triple: Option<&str>,
) -> PathBuf {
    let directory = if release { "release" } else { "debug" };
    let extension = if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    };
    let mut output = root.join("target");
    if let Some(target_triple) = target_triple {
        output.push(target_triple);
    }
    output
        .join(directory)
        .join(format!("lib{}.{extension}", library_name(&plan.identity)))
}

fn run_cargo(mut command: Command, action: &str) -> Result<(), String> {
    let output = command
        .output()
        .map_err(|error| format!("cannot start Cargo while {action}: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let mut detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if detail.is_empty() {
        detail = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    }
    if detail.is_empty() {
        detail = format!("Cargo exited with {}", output.status);
    }
    Err(format!("Cargo failed while {action}: {detail}"))
}

fn portable_relative(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

pub(super) fn reject_symlinks_recursively(directory: &Path) -> Result<(), String> {
    for entry in fs::read_dir(directory)
        .map_err(|error| format!("cannot inspect Cargo target directory: {error}"))?
    {
        let entry = entry.map_err(|error| format!("cannot inspect Cargo target entry: {error}"))?;
        let metadata = fs::symlink_metadata(entry.path())
            .map_err(|error| format!("cannot inspect Cargo target path: {error}"))?;
        if metadata.file_type().is_symlink() {
            return Err(format!(
                "refusing symlink in Cargo target directory: {}",
                entry.path().display()
            ));
        }
        if metadata.is_dir() {
            reject_symlinks_recursively(&entry.path())?;
        }
    }
    Ok(())
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
