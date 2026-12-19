//! Version 2 of the private Ashe bridge recipe for bounded Rust API discovery.

use std::path::{Component, Path, PathBuf};

use sha2::{Digest, Sha256};
use toml::{Table, Value};

const FORMAT_NAME: &str = "ashe-bridge";
const FORMAT_VERSION: i64 = 2;
const DISCOVERY_KIND: &str = "rustdoc.functions.v1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RustApiRecipe {
    pub(crate) module: String,
    pub(crate) toolchain: String,
    pub(crate) cargo_version: String,
    pub(crate) rustdoc_version: String,
    pub(crate) rustdoc_format_version: u64,
    pub(crate) target: String,
    pub(crate) dependency: Dependency,
    pub(crate) bindings: Vec<Binding>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Dependency {
    pub(crate) name: String,
    pub(crate) version: String,
    pub(crate) path: Option<PathBuf>,
    pub(crate) default_features: bool,
    pub(crate) features: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Binding {
    pub(crate) rust_item: String,
    pub(crate) ashe_name: String,
    pub(crate) string_abi: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DiscoveryPlan {
    pub(crate) identity: String,
    pub(crate) root: PathBuf,
    pub(crate) cargo_manifest: PathBuf,
    pub(crate) cargo_lock: PathBuf,
    pub(crate) cargo_target: PathBuf,
}

impl RustApiRecipe {
    pub(crate) fn parse(source: &str) -> Result<Self, String> {
        let root = source
            .parse::<Table>()
            .map_err(|error| format!("invalid AsheBridge.toml: {error}"))?;
        keys(
            &root,
            &[
                "format",
                "version",
                "module",
                "toolchain",
                "cargo_version",
                "rustdoc_version",
                "rustdoc_format_version",
                "target",
                "dependency",
                "discovery",
                "bindings",
            ],
        )?;
        if string(&root, "format")? != FORMAT_NAME {
            return Err(format!("format must be `{FORMAT_NAME}`"));
        }
        if integer(&root, "version")? != FORMAT_VERSION {
            return Err(format!(
                "unsupported Rust API recipe version; expected {FORMAT_VERSION}"
            ));
        }

        let module = string(&root, "module")?.to_owned();
        crate::bridge_recipe::require_identifier("module", &module)
            .map_err(|error| error.to_string())?;
        let toolchain = string(&root, "toolchain")?.to_owned();
        if !valid_toolchain(&toolchain) {
            return Err("toolchain must be a portable rustup toolchain name".into());
        }
        let cargo_version = string(&root, "cargo_version")?.to_owned();
        let rustdoc_version = string(&root, "rustdoc_version")?.to_owned();
        if !cargo_version.starts_with("cargo ") || !rustdoc_version.starts_with("rustdoc ") {
            return Err(
                "cargo_version and rustdoc_version must be exact --version output lines".into(),
            );
        }
        if cargo_version.contains(['\n', '\r']) || rustdoc_version.contains(['\n', '\r']) {
            return Err("tool version pins must each be a single line".into());
        }
        let rustdoc_format_version = integer(&root, "rustdoc_format_version")?;
        let rustdoc_format_version = u64::try_from(rustdoc_format_version)
            .map_err(|_| "rustdoc_format_version must be a non-negative integer".to_owned())?;
        if rustdoc_format_version == 0 {
            return Err("rustdoc_format_version must be nonzero".into());
        }
        let target = string(&root, "target")?.to_owned();
        if !valid_target(&target) {
            return Err("target must be an explicit portable target triple".into());
        }

        let dependency_table = table(&root, "dependency")?;
        keys(
            dependency_table,
            &["crate", "version", "path", "default_features", "features"],
        )?;
        let name = string(dependency_table, "crate")?.to_owned();
        if !valid_crate_name(&name) {
            return Err("dependency.crate must be a valid Cargo package name".into());
        }
        let version = string(dependency_table, "version")?.to_owned();
        if !exact_version(&version) {
            return Err(
                "dependency.version must be an exact stable version such as `=1.2.3`".into(),
            );
        }
        let path = dependency_table
            .get("path")
            .map(|value| value.as_str().ok_or("dependency.path must be a string"))
            .transpose()?
            .map(PathBuf::from);
        if path
            .as_ref()
            .is_some_and(|path| !valid_dependency_path(path))
        {
            return Err("dependency.path must be a normalized relative Cargo path".into());
        }
        let default_features = boolean(dependency_table, "default_features")?;
        let mut features = strings(dependency_table, "features")?;
        if features.iter().any(|feature| !valid_feature(feature)) {
            return Err("dependency.features contains an invalid Cargo feature name".into());
        }
        features.sort();
        if features.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err("dependency.features must not contain duplicates".into());
        }

        let discovery = table(&root, "discovery")?;
        keys(discovery, &["kind"])?;
        if string(discovery, "kind")? != DISCOVERY_KIND {
            return Err(format!("discovery.kind must be `{DISCOVERY_KIND}`"));
        }

        let values = root
            .get("bindings")
            .and_then(Value::as_array)
            .ok_or("recipe key `bindings` must be an array of tables")?;
        if values.is_empty() {
            return Err("bindings must contain at least one exact Rust item".into());
        }
        let mut bindings = Vec::with_capacity(values.len());
        for (index, value) in values.iter().enumerate() {
            let binding = value
                .as_table()
                .ok_or_else(|| format!("bindings[{index}] must be a table"))?;
            keys_optional(binding, &["rust_item", "ashe_name"], &["string_abi"])?;
            let rust_item = string(binding, "rust_item")?.to_owned();
            if !valid_rust_item(&rust_item) {
                return Err(format!(
                    "bindings[{index}].rust_item must be a fully qualified item rooted at the dependency library name"
                ));
            }
            let ashe_name = string(binding, "ashe_name")?.to_owned();
            crate::bridge_recipe::require_identifier("bindings.ashe_name", &ashe_name)
                .map_err(|error| error.to_string())?;
            let string_abi = binding
                .get("string_abi")
                .map(|value| value.as_str().ok_or("bindings.string_abi must be a string"))
                .transpose()?
                .map(str::to_owned);
            if string_abi
                .as_deref()
                .is_some_and(|abi| abi != "ashe.string.v1")
            {
                return Err("bindings.string_abi supports only `ashe.string.v1`".into());
            }
            bindings.push(Binding {
                rust_item,
                ashe_name,
                string_abi,
            });
        }
        bindings.sort_by(|left, right| left.rust_item.cmp(&right.rust_item));
        for (index, binding) in bindings.iter().enumerate() {
            if bindings[..index].iter().any(|previous| {
                previous.rust_item == binding.rust_item || previous.ashe_name == binding.ashe_name
            }) {
                return Err("bindings must have unique Rust item and Ashe names".into());
            }
        }

        Ok(Self {
            module,
            toolchain,
            cargo_version,
            rustdoc_version,
            rustdoc_format_version,
            target,
            dependency: Dependency {
                name,
                version,
                path,
                default_features,
                features,
            },
            bindings,
        })
    }

    pub(crate) fn plan(&self) -> DiscoveryPlan {
        let identity = self.identity();
        let root = PathBuf::from("Generated/AsheRust")
            .join(&self.module)
            .join(&identity);
        DiscoveryPlan {
            identity,
            cargo_manifest: root.join("Cargo.toml"),
            cargo_lock: root.join("Cargo.lock"),
            cargo_target: root.join("target"),
            root,
        }
    }

    fn identity(&self) -> String {
        let mut fields = vec![
            FORMAT_NAME.to_owned(),
            FORMAT_VERSION.to_string(),
            self.module.clone(),
            self.toolchain.clone(),
            self.cargo_version.clone(),
            self.rustdoc_version.clone(),
            self.rustdoc_format_version.to_string(),
            self.target.clone(),
            self.dependency.name.clone(),
            self.dependency.version.clone(),
            format!("default_features={}", self.dependency.default_features),
            self.dependency.path.as_ref().map_or_else(
                || "registry".to_owned(),
                |path| path.to_string_lossy().into_owned(),
            ),
        ];
        fields.extend(
            self.dependency
                .features
                .iter()
                .map(|feature| format!("feature={feature}")),
        );
        for binding in &self.bindings {
            fields.push(format!("item={}", binding.rust_item));
            fields.push(format!("ashe={}", binding.ashe_name));
            fields.push(format!("string_abi={:?}", binding.string_abi));
        }
        let digest = Sha256::digest(fields.join("\n").as_bytes());
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

fn keys(table: &Table, expected: &[&str]) -> Result<(), String> {
    for key in table.keys() {
        if !expected.contains(&key.as_str()) {
            return Err(format!("unknown recipe key `{key}`"));
        }
    }
    for key in expected {
        if !table.contains_key(*key) {
            return Err(format!("missing recipe key `{key}`"));
        }
    }
    Ok(())
}

fn keys_optional(table: &Table, required: &[&str], optional: &[&str]) -> Result<(), String> {
    for key in table.keys() {
        if !required.contains(&key.as_str()) && !optional.contains(&key.as_str()) {
            return Err(format!("unknown recipe key `{key}`"));
        }
    }
    for key in required {
        if !table.contains_key(*key) {
            return Err(format!("missing recipe key `{key}`"));
        }
    }
    Ok(())
}

fn table<'a>(root: &'a Table, key: &str) -> Result<&'a Table, String> {
    root.get(key)
        .and_then(Value::as_table)
        .ok_or_else(|| format!("recipe key `{key}` must be a table"))
}

fn string<'a>(table: &'a Table, key: &str) -> Result<&'a str, String> {
    table
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("recipe key `{key}` must be a string"))
}

fn integer(table: &Table, key: &str) -> Result<i64, String> {
    table
        .get(key)
        .and_then(Value::as_integer)
        .ok_or_else(|| format!("recipe key `{key}` must be an integer"))
}

fn boolean(table: &Table, key: &str) -> Result<bool, String> {
    table
        .get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| format!("recipe key `{key}` must be a boolean"))
}

fn strings(table: &Table, key: &str) -> Result<Vec<String>, String> {
    table
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("recipe key `{key}` must be an array of strings"))?
        .iter()
        .map(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("recipe key `{key}` must be an array of strings"))
        })
        .collect()
}

fn valid_toolchain(value: &str) -> bool {
    let Some(date) = value.strip_prefix("nightly-") else {
        return false;
    };
    let bytes = date.as_bytes();
    bytes.len() == 10
        && bytes[0..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[7] == b'-'
        && bytes[8..10].iter().all(u8::is_ascii_digit)
}

fn valid_target(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        && value.split('-').count() >= 3
}

fn valid_crate_name(value: &str) -> bool {
    !value.is_empty()
        && value.as_bytes()[0].is_ascii_alphabetic()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn exact_version(value: &str) -> bool {
    let Some(version) = value.strip_prefix('=') else {
        return false;
    };
    let parts = version.split('.').collect::<Vec<_>>();
    parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty()
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && (part.len() == 1 || !part.starts_with('0'))
        })
}

fn valid_feature(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn valid_rust_item(value: &str) -> bool {
    let Some((root, path)) = value.split_once("::") else {
        return false;
    };
    let valid_part = |part: &str| {
        !part.is_empty()
            && part.bytes().enumerate().all(|(index, byte)| {
                byte == b'_'
                    || byte.is_ascii_alphanumeric() && (index > 0 || !byte.is_ascii_digit())
            })
    };
    valid_part(root) && !path.is_empty() && path.split("::").all(valid_part)
}

fn valid_dependency_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && !path.is_absolute()
        && path.components().all(|component| match component {
            Component::Normal(name) => name.to_str().is_some_and(|name| {
                !name.is_empty()
                    && name.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'@')
                    })
            }),
            Component::ParentDir => true,
            _ => false,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECIPE: &str = r#"
format = "ashe-bridge"
version = 2
module = "RustFixture"
toolchain = "nightly-2026-12-16"
cargo_version = "cargo 1.102.0-nightly (7eba9fe95 2026-12-11)"
rustdoc_version = "rustdoc 1.102.0-nightly (2c3183f9c 2026-12-15)"
rustdoc_format_version = 61
target = "aarch64-apple-darwin"

[dependency]
crate = "ashe_c2_api_fixture"
version = "=0.1.0"
path = "fixtures/api"
default_features = false
features = ["extra_api"]

[discovery]
kind = "rustdoc.functions.v1"

[[bindings]]
rust_item = "ashe_c2_api_fixture::add"
ashe_name = "add"
"#;

    #[test]
    fn parses_explicit_reproducible_discovery_configuration() {
        let recipe = RustApiRecipe::parse(RECIPE).expect("valid recipe");
        assert_eq!(recipe.target, "aarch64-apple-darwin");
        assert_eq!(recipe.dependency.features, ["extra_api"]);
        assert_eq!(recipe.bindings[0].rust_item, "ashe_c2_api_fixture::add");
        assert_eq!(recipe.plan().identity.len(), 64);
    }

    #[test]
    fn rejects_unknown_configuration_and_ambiguous_bindings() {
        assert!(
            RustApiRecipe::parse(&RECIPE.replace("version = 2", "version = 3"))
                .unwrap_err()
                .contains("expected 2")
        );
        assert!(
            RustApiRecipe::parse(&RECIPE.replace(
                "target = \"aarch64-apple-darwin\"",
                "target = \"unknown target\""
            ))
            .unwrap_err()
            .contains("target triple")
        );
        assert!(
            RustApiRecipe::parse(&RECIPE.replace("path = \"fixtures/api\"", "path = \"/tmp/api\""))
                .unwrap_err()
                .contains("normalized relative Cargo path")
        );
        assert!(
            RustApiRecipe::parse(
                &RECIPE.replace("version = 2", "version = 2\nunknown_option = true")
            )
            .unwrap_err()
            .contains("unknown recipe key")
        );
        let duplicate = RECIPE.replace(
            "[[bindings]]",
            "[[bindings]]\nrust_item = \"ashe_c2_api_fixture::add\"\nashe_name = \"add\"\n\n[[bindings]]",
        );
        assert!(
            RustApiRecipe::parse(&duplicate)
                .unwrap_err()
                .contains("unique Rust item")
        );
    }

    #[test]
    fn rejects_moving_or_malformed_nightly_toolchains() {
        assert!(!valid_toolchain("nightly"));
        assert!(!valid_toolchain("stable"));
        assert!(!valid_toolchain("nightly-2026-1-16"));
        assert!(valid_toolchain("nightly-2026-12-16"));
    }
}
