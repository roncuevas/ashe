//! External C shared library whose identity function LLVM cannot see into.
//! Shared by the IEEE and float-to-integer matrices.

use std::fs;
use std::path::Path;
use std::process::Command;

pub(crate) const OPAQUE_LIBRARY: &str = "ashe_ieee_opaque";

/// Builds the C shared library whose identity function is opaque to LLVM.
pub(crate) fn build_opaque_library(directory: &Path) {
    let source = directory.join("opaque.c");
    fs::write(
        &source,
        "double opaque_identity(double value) { return value; }\n",
    )
    .expect("write opaque C fixture");
    let extension = if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    };
    let output = directory.join(format!("lib{OPAQUE_LIBRARY}.{extension}"));
    let mut clang = Command::new("clang");
    clang.arg("-fPIC");
    clang.arg(if cfg!(target_os = "macos") {
        "-dynamiclib"
    } else {
        "-shared"
    });
    let compile = clang
        .arg(&source)
        .arg("-o")
        .arg(&output)
        .output()
        .expect("run Clang for the opaque fixture");
    assert!(
        compile.status.success(),
        "opaque fixture build failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
}
