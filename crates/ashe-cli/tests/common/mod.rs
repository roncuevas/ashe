#![allow(dead_code)]

pub(crate) use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::process::Output;
use std::sync::atomic::AtomicUsize;
pub(crate) use std::sync::atomic::Ordering;

pub(crate) static NEXT_FILE_ID: AtomicUsize = AtomicUsize::new(0);

pub(crate) const LIVE_ALLOCATIONS_PROBE: &str = r#"
@.ashe_test_live_format = private unnamed_addr constant [24 x i8] c"live allocations: %lld\0A\00"
define internal void @ashe_test_assert_no_live_allocations() {
entry:
  %head = load ptr, ptr @.ashe.allocations
  br label %loop
loop:
  %node = phi ptr [ %head, %entry ], [ %next, %advance ]
  %count = phi i64 [ 0, %entry ], [ %next_count, %advance ]
  %finished = icmp eq ptr %node, null
  br i1 %finished, label %check, label %advance
advance:
  %next_slot = getelementptr { ptr, ptr }, ptr %node, i32 0, i32 1
  %next = load ptr, ptr %next_slot
  %next_count = add i64 %count, 1
  br label %loop
check:
  %empty = icmp eq i64 %count, 0
  br i1 %empty, label %clean, label %leaked
leaked:
  call i32 (ptr, ...) @printf(ptr @.ashe_test_live_format, i64 %count)
  call i32 @fflush(ptr null)
  call void @abort()
  unreachable
clean:
  ret void
}
"#;

pub(crate) struct SourceFile(PathBuf);

impl SourceFile {
    pub(crate) fn new(source: &str) -> Self {
        Self::new_bytes(source.as_bytes())
    }

    pub(crate) fn path(&self) -> &std::path::Path {
        &self.0
    }

    pub(crate) fn new_bytes(bytes: &[u8]) -> Self {
        let file_id = NEXT_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "ashe-cli-check-{}-{file_id}.ashe",
            std::process::id()
        ));
        fs::write(&path, bytes).expect("write temporary source bytes");
        Self(path)
    }
}

impl Drop for SourceFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub(crate) fn markdown_file(path: &str) -> String {
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    fs::read_to_string(repository.join(path))
        .unwrap_or_else(|error| panic!("read documentation file {path}: {error}"))
}

pub(crate) fn first_ashe_code_block(markdown: &str, path: &str) -> String {
    markdown
        .split_once("```ashe\n")
        .and_then(|(_, remainder)| remainder.split_once("\n```"))
        .map(|(example, _)| example.to_owned())
        .unwrap_or_else(|| panic!("documentation file {path} has no Ashe code block"))
}

pub(crate) fn first_ashe_markdown_example(path: &str) -> String {
    first_ashe_code_block(&markdown_file(path), path)
}

pub(crate) struct BuiltFile(pub(crate) PathBuf);

impl Drop for BuiltFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let mut debug_bundle = self.0.as_os_str().to_os_string();
        debug_bundle.push(".dSYM");
        let _ = fs::remove_dir_all(PathBuf::from(debug_bundle));
    }
}

pub(crate) fn snapshot_files(root: &std::path::Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn collect(
        root: &std::path::Path,
        directory: &std::path::Path,
        files: &mut Vec<(PathBuf, Vec<u8>)>,
    ) {
        for entry in fs::read_dir(directory).expect("read artifact directory") {
            let path = entry.expect("read artifact entry").path();
            if path.is_dir() {
                collect(root, &path, files);
            } else if path.is_file() {
                files.push((
                    path.strip_prefix(root)
                        .expect("artifact file is inside root")
                        .to_path_buf(),
                    fs::read(path).expect("read artifact file"),
                ));
            }
        }
    }

    let mut files = Vec::new();
    collect(root, root, &mut files);
    files.sort_by(|left, right| left.0.cmp(&right.0));
    files
}

pub(crate) fn run_check(path: &std::path::Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ashe"))
        .arg("check")
        .arg(path)
        .output()
        .expect("run ashe check")
}
