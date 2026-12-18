use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_PROJECT: AtomicUsize = AtomicUsize::new(0);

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

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        let id = NEXT_PROJECT.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("ashe-bridge-recipe-{}-{id}", std::process::id()));
        fs::create_dir_all(&root).expect("create recipe test project");
        fs::write(
            root.join("Package.ashe"),
            "package \"Demo\" { version \"0.1.0\" }",
        )
        .expect("write package manifest");
        fs::write(root.join("AsheBridge.toml"), RECIPE).expect("write bridge recipe");
        Self(root)
    }

    fn plan(&self) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_ashe"))
            .args(["bridge", "plan", "AsheBridge.toml"])
            .current_dir(&self.0)
            .output()
            .expect("run recipe planner")
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn cli_plans_a_recipe_deterministically_without_writing_generated_files() {
    let project = Project::new();
    let first = project.plan();
    let second = project.plan();

    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert_eq!(first.stdout, second.stdout);
    assert!(first.stderr.is_empty());
    let output = String::from_utf8(first.stdout).expect("planner output is UTF-8");
    assert!(output.contains("recipe: serde_json.value_compact.v1"));
    assert!(output.contains("serde_json =1.0.157"));
    assert!(output.contains("Sources/JSON.ashe"));
    assert!(output.contains("Sources/JSON.asheffi"));
    assert!(output.contains("Cargo.lock"));
    assert!(output.contains("target"));
    assert!(!project.0.join("Generated").exists());
}

#[test]
fn cli_rejects_invalid_recipe_without_creating_generated_paths() {
    let project = Project::new();
    fs::write(
        project.0.join("AsheBridge.toml"),
        RECIPE.replace("module = \"JSON\"", "module = \"../JSON\""),
    )
    .expect("write invalid recipe");

    let output = project.plan();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("portable ASCII identifier"));
    assert!(!project.0.join("Generated").exists());
}
