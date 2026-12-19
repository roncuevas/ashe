//! Strict parser for the versioned C2 binding overlay.

use std::path::{Component, Path, PathBuf};

use serde_json::json;
use toml::{Table, Value as TomlValue};

const FORMAT: &str = "ashe-rust-bindings";
const FORMAT_VERSION: i64 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BindingsRecipe {
    pub(super) discovery_recipe: PathBuf,
    pub(super) functions: Vec<FunctionError>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FunctionError {
    pub(super) ashe_name: String,
    pub(super) throws: String,
}

impl BindingsRecipe {
    pub(super) fn parse(source: &str) -> Result<Self, String> {
        let root = source
            .parse::<Table>()
            .map_err(|error| format!("invalid AsheRustBindings.toml: {error}"))?;
        require_keys(
            &root,
            &["format", "version", "discovery_recipe", "functions"],
        )?;
        if get_string(&root, "format")? != FORMAT {
            return Err(format!("format must be `{FORMAT}`"));
        }
        if get_integer(&root, "version")? != FORMAT_VERSION {
            return Err(format!(
                "unsupported AsheRustBindings.toml version; expected {FORMAT_VERSION}"
            ));
        }
        let discovery_recipe = PathBuf::from(get_string(&root, "discovery_recipe")?);
        if discovery_recipe.is_absolute()
            || discovery_recipe
                .components()
                .any(|component| !matches!(component, Component::Normal(_)))
            || discovery_recipe != Path::new("AsheBridge.toml")
        {
            return Err(
                "discovery_recipe must be the normalized package-root path `AsheBridge.toml`"
                    .into(),
            );
        }
        let values = root
            .get("functions")
            .and_then(TomlValue::as_array)
            .ok_or("recipe key `functions` must be an array of tables")?;
        if values.is_empty() {
            return Err("functions must contain at least one binding reference".into());
        }
        let mut functions = Vec::with_capacity(values.len());
        for (index, value) in values.iter().enumerate() {
            let function = value
                .as_table()
                .ok_or_else(|| format!("functions[{index}] must be a table"))?;
            require_keys(function, &["ashe_name", "throws"])?;
            let ashe_name = get_string(function, "ashe_name")?.to_owned();
            crate::bridge_recipe::require_identifier("functions.ashe_name", &ashe_name)
                .map_err(|error| error.to_string())?;
            let throws = get_string(function, "throws")?.to_owned();
            crate::bridge_recipe::require_identifier("functions.throws", &throws)
                .map_err(|error| error.to_string())?;
            functions.push(FunctionError { ashe_name, throws });
        }
        functions.sort_by(|left, right| left.ashe_name.cmp(&right.ashe_name));
        if functions
            .windows(2)
            .any(|pair| pair[0].ashe_name == pair[1].ashe_name)
        {
            return Err("functions must reference unique Ashe binding names".into());
        }
        Ok(Self {
            discovery_recipe,
            functions,
        })
    }
}

pub(super) fn canonical_overlay(recipe: &BindingsRecipe) -> Result<Vec<u8>, String> {
    let value = json!({
        "format": FORMAT,
        "version": FORMAT_VERSION,
        "discovery_recipe": recipe.discovery_recipe,
        "functions": recipe.functions.iter().map(|function| json!({
            "ashe_name": function.ashe_name,
            "throws": function.throws,
        })).collect::<Vec<_>>(),
    });
    serde_json::to_vec(&value)
        .map_err(|error| format!("cannot canonicalize bindings recipe: {error}"))
}

fn require_keys(table: &Table, required: &[&str]) -> Result<(), String> {
    for key in table.keys() {
        if !required.contains(&key.as_str()) {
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

fn get_string<'a>(table: &'a Table, key: &str) -> Result<&'a str, String> {
    table
        .get(key)
        .and_then(TomlValue::as_str)
        .ok_or_else(|| format!("recipe key `{key}` must be a string"))
}

fn get_integer(table: &Table, key: &str) -> Result<i64, String> {
    table
        .get(key)
        .and_then(TomlValue::as_integer)
        .ok_or_else(|| format!("recipe key `{key}` must be an integer"))
}
