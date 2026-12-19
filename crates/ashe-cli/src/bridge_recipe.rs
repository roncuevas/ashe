//! Versioned input contract for the bounded v0.8-B serde_json recipe.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ashe_lexer::{TokenKind, lex};
use sha2::{Digest, Sha256};
use toml::{Table, Value};

const FORMAT_NAME: &str = "ashe-bridge";
const FORMAT_VERSION: i64 = 1;
const GENERATED_OUTPUT_VERSION: i64 = 3;
const RECIPE_NAME: &str = "serde_json.value_compact.v1";
const MAX_PAYLOAD_LIMIT: i64 = 16_777_216;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BridgeRecipe {
    pub(crate) module: String,
    pub(crate) serde_json_version: String,
    pub(crate) max_payload_bytes: u64,
    pub(crate) function: String,
    pub(crate) argument: String,
    pub(crate) throws: String,
    pub(crate) errors: ErrorCases,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ErrorCases {
    pub(crate) invalid_argument: String,
    pub(crate) invalid_utf8: String,
    pub(crate) length_out_of_range: String,
    pub(crate) invalid_json: String,
    pub(crate) adapter_failure: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GenerationPlan {
    pub(crate) identity: String,
    pub(crate) root: PathBuf,
    pub(crate) ashe_source: PathBuf,
    pub(crate) ashe_metadata: PathBuf,
    pub(crate) cargo_manifest: PathBuf,
    pub(crate) rust_source: PathBuf,
    pub(crate) cargo_lock: PathBuf,
    pub(crate) cargo_target: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RecipeError(String);

impl std::fmt::Display for RecipeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl BridgeRecipe {
    pub(crate) fn parse(source: &str) -> Result<Self, RecipeError> {
        let root = source
            .parse::<Table>()
            .map_err(|error| RecipeError(format!("invalid AsheBridge.toml: {error}")))?;
        require_keys(
            &root,
            &[
                "format",
                "version",
                "module",
                "max_payload_bytes",
                "dependency",
                "operation",
                "errors",
            ],
        )?;

        if string(&root, "format")? != FORMAT_NAME {
            return Err(RecipeError(format!("format must be `{FORMAT_NAME}`")));
        }
        if integer(&root, "version")? != FORMAT_VERSION {
            return Err(RecipeError(format!(
                "unsupported AsheBridge.toml version; expected {FORMAT_VERSION}"
            )));
        }

        let module = string(&root, "module")?.to_owned();
        require_identifier("module", &module)?;
        if is_reserved_windows_path_component(&module) {
            return Err(RecipeError(
                "module must not be a reserved Windows path component".into(),
            ));
        }
        let max_payload_bytes = integer(&root, "max_payload_bytes")?;
        if !(1..=MAX_PAYLOAD_LIMIT).contains(&max_payload_bytes) {
            return Err(RecipeError(format!(
                "max_payload_bytes must be between 1 and {MAX_PAYLOAD_LIMIT}"
            )));
        }

        let dependency = table(&root, "dependency")?;
        require_keys(
            dependency,
            &["crate", "version", "default_features", "features"],
        )?;
        if string(dependency, "crate")? != "serde_json" {
            return Err(RecipeError(
                "dependency.crate must be `serde_json` for this recipe".into(),
            ));
        }
        let serde_json_version = string(dependency, "version")?.to_owned();
        if !is_exact_stable_version(&serde_json_version) {
            return Err(RecipeError(
                "dependency.version must be an exact stable Cargo version such as `=1.0.157`"
                    .into(),
            ));
        }
        if boolean(dependency, "default_features")? {
            return Err(RecipeError(
                "dependency.default_features must be false for this recipe".into(),
            ));
        }
        if strings(dependency, "features")? != ["std"] {
            return Err(RecipeError(
                "dependency.features must be exactly `[\"std\"]` for this recipe".into(),
            ));
        }

        let operation = table(&root, "operation")?;
        require_keys(
            operation,
            &[
                "recipe",
                "function",
                "argument",
                "argument_type",
                "ownership",
                "result_type",
                "throws",
            ],
        )?;
        if string(operation, "recipe")? != RECIPE_NAME {
            return Err(RecipeError(format!(
                "operation.recipe must be `{RECIPE_NAME}`"
            )));
        }
        if string(operation, "argument_type")? != "String"
            || string(operation, "ownership")? != "borrow"
            || string(operation, "result_type")? != "String"
        {
            return Err(RecipeError(
                "this recipe requires a borrowed String argument and a String result".into(),
            ));
        }
        let function = string(operation, "function")?.to_owned();
        let argument = string(operation, "argument")?.to_owned();
        let throws = string(operation, "throws")?.to_owned();
        require_identifier("operation.function", &function)?;
        require_identifier("operation.argument", &argument)?;
        require_identifier("operation.throws", &throws)?;

        let errors = parse_errors(table(&root, "errors")?)?;
        let error_cases = [
            &errors.invalid_argument,
            &errors.invalid_utf8,
            &errors.length_out_of_range,
            &errors.invalid_json,
            &errors.adapter_failure,
        ];
        for case in &error_cases {
            require_identifier("errors case", case)?;
        }
        for (index, case) in error_cases.iter().enumerate() {
            if error_cases[..index].contains(case) {
                return Err(RecipeError("error case names must be distinct".into()));
            }
        }

        Ok(Self {
            module,
            serde_json_version,
            max_payload_bytes: max_payload_bytes as u64,
            function,
            argument,
            throws,
            errors,
        })
    }

    /// Returns a stable SHA-256 identity independent of TOML key order or trivia.
    pub(crate) fn identity(&self) -> String {
        let canonical = [
            FORMAT_NAME.to_owned(),
            FORMAT_VERSION.to_string(),
            GENERATED_OUTPUT_VERSION.to_string(),
            self.module.clone(),
            self.max_payload_bytes.to_string(),
            "serde_json".to_owned(),
            self.serde_json_version.clone(),
            "default_features=false".to_owned(),
            "features=std".to_owned(),
            RECIPE_NAME.to_owned(),
            self.function.clone(),
            self.argument.clone(),
            "argument_type=String".to_owned(),
            "ownership=borrow".to_owned(),
            "result_type=String".to_owned(),
            self.throws.clone(),
            self.errors.invalid_argument.clone(),
            self.errors.invalid_utf8.clone(),
            self.errors.length_out_of_range.clone(),
            self.errors.invalid_json.clone(),
            self.errors.adapter_failure.clone(),
        ]
        .join("\n");
        let digest = Sha256::digest(canonical.as_bytes());
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    pub(crate) fn plan(&self) -> GenerationPlan {
        let root = PathBuf::from("Generated/AsheRust")
            .join(&self.module)
            .join(self.identity());
        GenerationPlan {
            identity: self.identity(),
            ashe_source: root.join("Sources").join(format!("{}.ashe", self.module)),
            ashe_metadata: root
                .join("Sources")
                .join(format!("{}.asheffi", self.module)),
            cargo_manifest: root.join("Cargo.toml"),
            rust_source: root.join("src/lib.rs"),
            cargo_lock: root.join("Cargo.lock"),
            cargo_target: root.join("target"),
            root,
        }
    }
}

pub(super) fn run(arguments: &[OsString]) -> ExitCode {
    match arguments.first().and_then(|command| command.to_str()) {
        Some("plan") if arguments.iter().any(|argument| argument == "--bindings") => {
            crate::rust_api_bindings::run_plan(&arguments[1..])
        }
        Some("generate") if arguments.iter().any(|argument| argument == "--bindings") => {
            crate::rust_api_bindings::run_generate(&arguments[1..])
        }
        Some("plan") => run_plan(&arguments[1..]),
        Some("build") => crate::bridge_generator::run_build(&arguments[1..]),
        Some("discover") => crate::rust_api_discovery::run(&arguments[1..]),
        _ => {
            eprintln!(
                "usage: ashe bridge <plan|generate|build|discover> <AsheBridge.toml> [options]"
            );
            eprintln!(
                "       ashe bridge plan <AsheBridge.toml> --bindings AsheRustBindings.toml [--offline]"
            );
            eprintln!(
                "       ashe bridge generate <AsheBridge.toml> --bindings AsheRustBindings.toml [--locked] [--offline]"
            );
            ExitCode::from(2)
        }
    }
}

fn run_plan(arguments: &[OsString]) -> ExitCode {
    if arguments.len() != 1 {
        eprintln!("usage: ashe bridge plan <AsheBridge.toml>");
        return ExitCode::from(2);
    }
    let recipe_path = PathBuf::from(&arguments[0]);
    let source = match fs::read_to_string(&recipe_path) {
        Ok(source) => source,
        Err(error) => {
            eprintln!(
                "ashe bridge plan: cannot read {}: {error}",
                recipe_path.display()
            );
            return ExitCode::FAILURE;
        }
    };
    let recipe = match BridgeRecipe::parse(&source) {
        Ok(recipe) => recipe,
        Err(error) => {
            eprintln!("ashe bridge plan: {error}");
            return ExitCode::FAILURE;
        }
    };
    let Some(package_root) = recipe_path
        .parent()
        .filter(|root| root.join("Package.ashe").is_file())
    else {
        eprintln!("ashe bridge plan: AsheBridge.toml must be in an Ashe package root");
        return ExitCode::FAILURE;
    };
    let package_root = if package_root.as_os_str().is_empty() {
        Path::new(".")
    } else {
        package_root
    };
    let package_root = match fs::canonicalize(package_root) {
        Ok(path) => path,
        Err(error) => {
            eprintln!("ashe bridge plan: cannot resolve package root: {error}");
            return ExitCode::FAILURE;
        }
    };
    let plan = recipe.plan();
    println!("recipe: {RECIPE_NAME}");
    println!(
        "dependency: serde_json {} (features: std; default features: off)",
        recipe.serde_json_version
    );
    println!("identity: {}", plan.identity);
    println!(
        "generated root: {}",
        package_root.join(&plan.root).display()
    );
    println!(
        "Ashe module: {}",
        package_root.join(plan.ashe_source).display()
    );
    println!(
        "adapter metadata: {}",
        package_root.join(plan.ashe_metadata).display()
    );
    println!(
        "Cargo lock: {}",
        package_root.join(plan.cargo_lock).display()
    );
    println!(
        "compiled target: {}",
        package_root.join(plan.cargo_target).display()
    );
    ExitCode::SUCCESS
}

fn parse_errors(errors: &Table) -> Result<ErrorCases, RecipeError> {
    require_keys(
        errors,
        &[
            "invalid_argument",
            "invalid_utf8",
            "length_out_of_range",
            "invalid_json",
            "adapter_failure",
        ],
    )?;
    Ok(ErrorCases {
        invalid_argument: string(errors, "invalid_argument")?.to_owned(),
        invalid_utf8: string(errors, "invalid_utf8")?.to_owned(),
        length_out_of_range: string(errors, "length_out_of_range")?.to_owned(),
        invalid_json: string(errors, "invalid_json")?.to_owned(),
        adapter_failure: string(errors, "adapter_failure")?.to_owned(),
    })
}

fn require_keys(table: &Table, expected: &[&str]) -> Result<(), RecipeError> {
    for key in table.keys() {
        if !expected.contains(&key.as_str()) {
            return Err(RecipeError(format!("unknown recipe key `{key}`")));
        }
    }
    for key in expected {
        if !table.contains_key(*key) {
            return Err(RecipeError(format!("missing recipe key `{key}`")));
        }
    }
    Ok(())
}

fn table<'a>(root: &'a Table, key: &str) -> Result<&'a Table, RecipeError> {
    root.get(key)
        .and_then(Value::as_table)
        .ok_or_else(|| RecipeError(format!("recipe key `{key}` must be a table")))
}

fn string<'a>(table: &'a Table, key: &str) -> Result<&'a str, RecipeError> {
    table
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| RecipeError(format!("recipe key `{key}` must be a string")))
}

fn integer(table: &Table, key: &str) -> Result<i64, RecipeError> {
    table
        .get(key)
        .and_then(Value::as_integer)
        .ok_or_else(|| RecipeError(format!("recipe key `{key}` must be an integer")))
}

fn boolean(table: &Table, key: &str) -> Result<bool, RecipeError> {
    table
        .get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| RecipeError(format!("recipe key `{key}` must be a boolean")))
}

fn strings<'a>(table: &'a Table, key: &str) -> Result<Vec<&'a str>, RecipeError> {
    table
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| RecipeError(format!("recipe key `{key}` must be an array of strings")))?
        .iter()
        .map(|value| {
            value.as_str().ok_or_else(|| {
                RecipeError(format!("recipe key `{key}` must be an array of strings"))
            })
        })
        .collect()
}

pub(crate) fn require_identifier(field: &str, value: &str) -> Result<(), RecipeError> {
    let is_ascii_identifier = !value.is_empty()
        && value.is_ascii()
        && value.bytes().enumerate().all(|(index, byte)| {
            byte == b'_' || byte.is_ascii_alphanumeric() && (index > 0 || !byte.is_ascii_digit())
        });
    let is_ashe_identifier = lex(value).is_ok_and(|tokens| {
        tokens.len() == 2
            && tokens[0].kind == TokenKind::Identifier
            && tokens[0].span.start == 0
            && tokens[0].span.end == value.len()
            && tokens[1].kind == TokenKind::Eof
    });
    if !is_ascii_identifier || !is_ashe_identifier {
        return Err(RecipeError(format!(
            "{field} must be a portable ASCII identifier"
        )));
    }
    Ok(())
}

fn is_reserved_windows_path_component(value: &str) -> bool {
    let uppercase = value.to_ascii_uppercase();
    matches!(uppercase.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            uppercase.strip_prefix(prefix).is_some_and(|suffix| {
                matches!(suffix, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9")
            })
        })
}

fn is_exact_stable_version(value: &str) -> bool {
    let Some(version) = value.strip_prefix('=') else {
        return false;
    };
    let parts = version.split('.').collect::<Vec<_>>();
    parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty()
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && (part.len() == 1 || !part.starts_with('0'))
                && part.parse::<u64>().is_ok()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECIPE: &str = r#"
format = "ashe-bridge"
version = 1
module = "JSON"
max_payload_bytes = 16777216

[dependency]
crate = "serde_json"
version = "=1.0.157"
default_features = false
features = ["std"]

[operation]
recipe = "serde_json.value_compact.v1"
function = "normalize"
argument = "document"
argument_type = "String"
ownership = "borrow"
result_type = "String"
throws = "JsonError"

[errors]
invalid_argument = "invalidArgument"
invalid_utf8 = "invalidUtf8"
length_out_of_range = "lengthOutOfRange"
invalid_json = "invalidJson"
adapter_failure = "adapterFailure"
"#;

    #[test]
    fn recipe_plan_and_identity_are_deterministic() {
        let first = BridgeRecipe::parse(RECIPE).expect("valid recipe");
        let second = BridgeRecipe::parse(RECIPE).expect("same valid recipe");

        assert_eq!(first, second);
        assert_eq!(first.identity(), second.identity());
        assert_eq!(first.plan(), second.plan());
        assert_eq!(
            first.plan().root,
            PathBuf::from("Generated/AsheRust/JSON").join(first.identity())
        );
        assert_eq!(first.identity().len(), 64);
        assert!(
            first
                .identity()
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
        );
        assert_eq!(
            first.plan().ashe_source,
            first.plan().root.join("Sources/JSON.ashe")
        );
        assert_eq!(
            first.plan().ashe_metadata,
            first.plan().root.join("Sources/JSON.asheffi")
        );
        assert_eq!(
            first.plan().cargo_lock,
            first.plan().root.join("Cargo.lock")
        );
        assert_eq!(first.plan().cargo_target, first.plan().root.join("target"));
    }

    #[test]
    fn formatting_and_key_order_do_not_change_recipe_identity() {
        let reordered = RECIPE
            .replace(
                "format = \"ashe-bridge\"\nversion = 1",
                "version = 1\nformat = \"ashe-bridge\"",
            )
            .replace(
                "module = \"JSON\"\nmax_payload_bytes = 16777216",
                "max_payload_bytes = 16777216\nmodule = \"JSON\"",
            );

        let first = BridgeRecipe::parse(RECIPE).expect("valid recipe");
        let second = BridgeRecipe::parse(&reordered).expect("same recipe with reordered fields");
        assert_eq!(first.identity(), second.identity());
    }

    #[test]
    fn dependency_version_changes_the_generated_identity() {
        let first = BridgeRecipe::parse(RECIPE).expect("valid recipe");
        let newer = BridgeRecipe::parse(&RECIPE.replace("=1.0.157", "=1.0.158"))
            .expect("valid exact version");
        assert_ne!(first.identity(), newer.identity());
    }

    #[test]
    fn rejects_unknown_fields_versions_features_and_signature_shapes() {
        for invalid in [
            RECIPE.replace("version = 1", "version = 2"),
            RECIPE.replace("module = \"JSON\"", "module = \"../JSON\""),
            RECIPE.replace("version = \"=1.0.157\"", "version = \"^1.0.157\""),
            RECIPE.replace(
                "version = \"=1.0.157\"",
                "version = \"=18446744073709551616.0.0\"",
            ),
            RECIPE.replace(
                "features = [\"std\"]",
                "features = [\"std\", \"preserve_order\"]",
            ),
            RECIPE.replace("ownership = \"borrow\"", "ownership = \"own\""),
            RECIPE.replace("module = \"JSON\"", "module = \"CON\""),
            RECIPE.replace("function = \"normalize\"", "function = \"throws\""),
            RECIPE.replace(
                "max_payload_bytes = 16777216",
                "max_payload_bytes = 16777217",
            ),
            RECIPE.replace(
                "format = \"ashe-bridge\"",
                "format = \"ashe-bridge\"\nextra = true",
            ),
        ] {
            assert!(
                BridgeRecipe::parse(&invalid).is_err(),
                "accepted invalid recipe:\n{invalid}"
            );
        }
    }

    #[test]
    fn rejects_duplicate_error_cases_and_non_identifiers() {
        let duplicate = RECIPE.replace(
            "invalid_json = \"invalidJson\"",
            "invalid_json = \"invalidUtf8\"",
        );
        let injection = RECIPE.replace("function = \"normalize\"", "function = \"normalize() {}\"");
        assert!(BridgeRecipe::parse(&duplicate).is_err());
        assert!(BridgeRecipe::parse(&injection).is_err());
    }
}
