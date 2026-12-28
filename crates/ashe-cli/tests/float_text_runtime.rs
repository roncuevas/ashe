//! Runtime-level checks for the Float64 and Float32 text layouts
//! (docs/FLOAT64_TEXT_FORMAT.md).
//!
//! The C drivers call `ashe_float64_text` or `ashe_float32_text` on bit
//! patterns read from stdin. The checks here are independent of Ryu:
//! round-trip, minimal digit count against Rust's shortest formatting of the
//! same width, and the layout rules themselves.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Which binary width a driver exercises. Each width has its own Ryu unit and
/// entry point; the layout file is shared.
#[derive(Clone, Copy, Debug)]
enum Width {
    Binary64,
    Binary32,
}

const DRIVER64: &str = r#"
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <locale.h>
const char *ashe_float64_text(double value);
int main(int argc, char **argv) {
    if (argc > 1 && strcmp(argv[1], "locale") == 0) {
        /* Always keep reading stdin so the writer never sees a broken pipe. */
        puts(setlocale(LC_ALL, "de_DE.UTF-8") ? "LOCALE_SET" : "LOCALE_UNAVAILABLE");
    }
    uint64_t bits;
    while (fread(&bits, sizeof bits, 1, stdin) == 1) {
        double value;
        memcpy(&value, &bits, sizeof value);
        const char *text = ashe_float64_text(value);
        if (strlen(text) >= 48) return 3;
        printf("%s\n", text);
    }
    return 0;
}
"#;

/// Reads 64-bit words and uses their low 32 bits as a binary32 pattern.
const DRIVER32: &str = r#"
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <locale.h>
const char *ashe_float32_text(float value);
int main(int argc, char **argv) {
    if (argc > 1 && strcmp(argv[1], "locale") == 0) {
        puts(setlocale(LC_ALL, "de_DE.UTF-8") ? "LOCALE_SET" : "LOCALE_UNAVAILABLE");
    }
    uint64_t word;
    while (fread(&word, sizeof word, 1, stdin) == 1) {
        uint32_t bits = (uint32_t)word;
        float value;
        memcpy(&value, &bits, sizeof value);
        const char *text = ashe_float32_text(value);
        if (strlen(text) >= 48) return 3;
        printf("%s\n", text);
    }
    return 0;
}
"#;

fn runtime_sources(width: Width) -> String {
    match width {
        Width::Binary64 => format!(
            "{}\n#define ASHE_FLOAT_TEXT_BINARY64 1\n{}",
            include_str!("../src/commands/float_text/vendor/ryu/ryu_d2s.c"),
            include_str!("../src/commands/float_text/ashe_float_text.c"),
        ),
        Width::Binary32 => format!(
            "{}\n#define ASHE_FLOAT_TEXT_BINARY32 1\n{}",
            include_str!("../src/commands/float_text/vendor/ryu/ryu_f2s.c"),
            include_str!("../src/commands/float_text/ashe_float_text.c"),
        ),
    }
}

fn driver_source(width: Width) -> &'static str {
    match width {
        Width::Binary64 => DRIVER64,
        Width::Binary32 => DRIVER32,
    }
}

struct Build {
    _root: PathBuf,
    binary: PathBuf,
}

fn build_driver(name: &str, width: Width, extra_flags: &[&str]) -> Build {
    let root = std::env::temp_dir().join(format!("ashe-float-text-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("create float text build directory");
    let runtime = root.join("runtime.c");
    std::fs::write(&runtime, runtime_sources(width)).expect("write float text runtime");
    let driver = root.join("driver.c");
    std::fs::write(&driver, driver_source(width)).expect("write float text driver");
    let binary = root.join("driver");
    let output = Command::new("clang")
        .args([
            "-std=c11",
            "-Wall",
            "-Werror=implicit-function-declaration",
            "-g",
        ])
        .args(extra_flags)
        .arg(&runtime)
        .arg(&driver)
        .arg("-lm")
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("run clang for float text driver");
    assert!(
        output.status.success(),
        "clang failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Build {
        _root: root,
        binary,
    }
}

fn run_driver(binary: &Path, args: &[&str], values: &[u64]) -> Vec<String> {
    let mut child = Command::new(binary)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn float text driver");
    let mut stdin = child.stdin.take().expect("driver stdin");
    let bytes: Vec<u8> = values.iter().flat_map(|bits| bits.to_ne_bytes()).collect();
    // Write on a separate thread: the driver's stdout is drained by
    // `wait_with_output` while input is still being written, so neither pipe
    // can fill and block the other.
    let writer = std::thread::spawn(move || {
        stdin.write_all(&bytes).expect("write float bit patterns");
    });
    let output = child
        .wait_with_output()
        .expect("wait for float text driver");
    writer.join().expect("join float bit writer");
    assert!(
        output.status.success(),
        "driver failed: {} {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("driver output is UTF-8")
        .lines()
        .map(str::to_owned)
        .collect()
}

/// Deterministic SplitMix64 stream: reproducible vectors without a dependency.
fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn vectors(width: Width) -> Vec<u64> {
    match width {
        Width::Binary64 => vectors64(),
        Width::Binary32 => vectors32(),
    }
}

fn vectors64() -> Vec<u64> {
    let mut values = vec![
        0.0f64.to_bits(),
        (-0.0f64).to_bits(),
        f64::INFINITY.to_bits(),
        f64::NEG_INFINITY.to_bits(),
        f64::NAN.to_bits(),
        (-f64::NAN).to_bits(),
        0x7ff0_0000_0000_0001,
        f64::MIN_POSITIVE.to_bits(),
        f64::from_bits(1).to_bits(),
        f64::MAX.to_bits(),
        (-f64::MAX).to_bits(),
    ];
    // Every power of two (asymmetric round-trip intervals at boundaries) and
    // every power of ten in the finite range.
    for exponent in -1074..=1023 {
        values.push(2f64.powi(exponent).to_bits());
    }
    for exponent in -323..=308 {
        values.push(
            format!("1e{exponent}")
                .parse::<f64>()
                .expect("parse power of ten")
                .to_bits(),
        );
    }
    let mut state = 0x00C0_FFEE_2B00_u64;
    while values.len() < 200_000 {
        values.push(splitmix64(&mut state));
    }
    values
}

/// Binary32 vectors use the same families at binary32 scale. Patterns are
/// stored in the low 32 bits of each word.
fn vectors32() -> Vec<u64> {
    let mut values: Vec<u64> = vec![
        0.0f32.to_bits().into(),
        (-0.0f32).to_bits().into(),
        f32::INFINITY.to_bits().into(),
        f32::NEG_INFINITY.to_bits().into(),
        f32::NAN.to_bits().into(),
        (-f32::NAN).to_bits().into(),
        0x7f80_0001,
        f32::MIN_POSITIVE.to_bits().into(),
        1, // smallest subnormal
        f32::MAX.to_bits().into(),
        (-f32::MAX).to_bits().into(),
    ];
    // Powers of two cover every binary32 exponent, including subnormals.
    for exponent in -149..=127 {
        values.push(u64::from(2f32.powi(exponent).to_bits()));
    }
    for exponent in -45..=38 {
        values.push(u64::from(
            format!("1e{exponent}")
                .parse::<f32>()
                .expect("parse power of ten")
                .to_bits(),
        ));
    }
    let mut state = 0x00B1_A532_u64;
    while values.len() < 200_000 {
        values.push(u64::from(splitmix64(&mut state) as u32));
    }
    values
}

/// The bit pattern as the width's own float, widened only for classification.
fn classify(bits: u64, width: Width) -> (bool, bool, bool, bool) {
    match width {
        Width::Binary64 => {
            let value = f64::from_bits(bits);
            (
                value.is_nan(),
                value.is_infinite(),
                value.is_sign_negative(),
                value == 0.0,
            )
        }
        Width::Binary32 => {
            let value = f32::from_bits(bits as u32);
            (
                value.is_nan(),
                value.is_infinite(),
                value.is_sign_negative(),
                value == 0.0,
            )
        }
    }
}

/// Significant digits and decimal exponent of Rust's shortest representation
/// at the given width.
fn shortest_digits(bits: u64, width: Width) -> (usize, i32) {
    let text = match width {
        Width::Binary64 => format!("{:e}", f64::from_bits(bits)),
        Width::Binary32 => format!("{:e}", f32::from_bits(bits as u32)),
    };
    let (mantissa, exponent) = text.split_once('e').expect("scientific text");
    let digits = mantissa.trim_start_matches('-').replace('.', "");
    (digits.len(), exponent.parse().expect("exponent"))
}

/// Whether `text` parses back to exactly the same pattern at the given width.
fn round_trips(bits: u64, text: &str, width: Width) -> bool {
    match width {
        Width::Binary64 => text
            .parse::<f64>()
            .is_ok_and(|value| value.to_bits() == bits),
        Width::Binary32 => text
            .parse::<f32>()
            .is_ok_and(|value| value.to_bits() == bits as u32),
    }
}

/// Checks one output against the approved layout rules, independently of Ryu.
fn check_layout(bits: u64, text: &str, width: Width) -> Result<(), String> {
    let (is_nan, is_infinite, negative_value, is_zero) = classify(bits, width);
    if is_nan {
        return (text == "nan")
            .then_some(())
            .ok_or_else(|| format!("NaN printed as {text}"));
    }
    if is_infinite {
        let expected = if negative_value { "-inf" } else { "inf" };
        return (text == expected)
            .then_some(())
            .ok_or_else(|| format!("infinity printed as {text}"));
    }
    if is_zero {
        let expected = if negative_value { "-0.0" } else { "0.0" };
        return (text == expected)
            .then_some(())
            .ok_or_else(|| format!("zero printed as {text}"));
    }
    let negative = negative_value;
    let body = text.strip_prefix('-').unwrap_or(text);
    if text.starts_with('-') != negative {
        return Err(format!("sign mismatch for {text}"));
    }
    let (digit_count, decimal_exponent) = shortest_digits(bits, width);
    if let Some((mantissa, exponent)) = body.split_once('e') {
        if (-4..16).contains(&decimal_exponent) {
            return Err(format!(
                "{text} uses scientific notation at exponent {decimal_exponent}"
            ));
        }
        let sign = exponent.chars().next().ok_or("missing exponent sign")?;
        if sign != '+' && sign != '-' {
            return Err(format!("{text} exponent lacks a sign"));
        }
        let magnitude = &exponent[1..];
        if magnitude.len() < 2 || !magnitude.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!("{text} exponent has fewer than two digits"));
        }
        if mantissa.contains('.') && mantissa.ends_with('0') {
            return Err(format!("{text} keeps trailing zeros"));
        }
        if !text.contains('e') || text.contains('E') {
            return Err(format!("{text} must use lowercase e"));
        }
        let parsed: i32 = exponent
            .parse()
            .map_err(|_| format!("bad exponent in {text}"))?;
        if parsed != decimal_exponent {
            return Err(format!("{text} exponent {parsed} != {decimal_exponent}"));
        }
        let mantissa_digits = mantissa.replace('.', "").len();
        if mantissa_digits != digit_count {
            return Err(format!(
                "{text} has {mantissa_digits} digits, shortest is {digit_count}"
            ));
        }
    } else {
        if !(-4..=15).contains(&decimal_exponent) {
            return Err(format!(
                "{text} uses fixed notation at exponent {decimal_exponent}"
            ));
        }
        let (integer, fraction) = body
            .split_once('.')
            .ok_or_else(|| format!("{text} has no decimal point"))?;
        if fraction.is_empty() || (fraction != "0" && fraction.ends_with('0')) {
            return Err(format!("{text} has an invalid fraction"));
        }
        if integer.len() > 1 && integer.starts_with('0') {
            return Err(format!("{text} has a leading zero"));
        }
        let significant = body.replace('.', "");
        let significant = significant.trim_start_matches('0').trim_end_matches('0');
        if significant.len() != digit_count && !(significant.is_empty() && digit_count == 1) {
            return Err(format!(
                "{text} has {} digits, shortest is {digit_count}",
                significant.len()
            ));
        }
    }
    if !round_trips(bits, text, width) {
        return Err(format!("{text} does not round-trip"));
    }
    Ok(())
}

fn check_all(binary: &Path, args: &[&str], width: Width) {
    let values = vectors(width);
    let outputs = run_driver(binary, args, &values);
    let start = usize::from(args.first() == Some(&"locale"));
    let lines = if start == 1 {
        assert_eq!(outputs[0], "LOCALE_SET", "locale not set");
        &outputs[1..]
    } else {
        &outputs[..]
    };
    assert_eq!(lines.len(), values.len(), "one output line per input");
    let failures: Vec<String> = values
        .iter()
        .zip(lines)
        .filter_map(|(bits, text)| {
            check_layout(*bits, text, width)
                .err()
                .map(|error| format!("{bits:#018x}: {error}"))
        })
        .take(10)
        .collect();
    assert!(failures.is_empty(), "layout violations: {failures:#?}");
}

#[test]
fn layout_matches_policy_for_generated_and_edge_vectors() {
    let build = build_driver("release", Width::Binary64, &["-O2"]);
    check_all(&build.binary, &[], Width::Binary64);
}

#[test]
fn layout_is_stable_under_address_and_undefined_sanitizers() {
    let build = build_driver(
        "sanitized",
        Width::Binary64,
        &[
            "-O1",
            "-fsanitize=address,undefined",
            "-fno-sanitize-recover=undefined",
            "-fno-omit-frame-pointer",
        ],
    );
    check_all(&build.binary, &[], Width::Binary64);
}

#[test]
fn binary32_layout_matches_policy_for_generated_and_edge_vectors() {
    let build = build_driver("release32", Width::Binary32, &["-O2"]);
    check_all(&build.binary, &[], Width::Binary32);
}

#[test]
fn binary32_layout_is_stable_under_address_and_undefined_sanitizers() {
    let build = build_driver(
        "sanitized32",
        Width::Binary32,
        &[
            "-O1",
            "-fsanitize=address,undefined",
            "-fno-sanitize-recover=undefined",
            "-fno-omit-frame-pointer",
        ],
    );
    check_all(&build.binary, &[], Width::Binary32);
}

#[test]
fn output_does_not_depend_on_locale() {
    let build = build_driver("locale", Width::Binary64, &["-O2"]);
    let values: Vec<u64> = [1.5f64, 1000.25, 0.1 + 0.2, -2.5e-7, 123456789.125]
        .iter()
        .map(|value| value.to_bits())
        .collect();
    let plain = run_driver(&build.binary, &[], &values);
    let localized = run_driver(&build.binary, &["locale"], &values);
    if localized.first().map(String::as_str) == Some("LOCALE_UNAVAILABLE") {
        eprintln!("de_DE.UTF-8 is unavailable on this host; locale independence not checked");
        return;
    }
    assert_eq!(&localized[1..], &plain[..], "locale changed the text");
    assert!(plain.contains(&"0.30000000000000004".to_owned()));
}

#[test]
fn binary32_output_does_not_depend_on_locale() {
    let build = build_driver("locale32", Width::Binary32, &["-O2"]);
    let values: Vec<u64> = [1.5f32, 1000.25, 0.1 + 0.2, -2.5e-7, 123456789.125]
        .iter()
        .map(|value| u64::from(value.to_bits()))
        .collect();
    let plain = run_driver(&build.binary, &[], &values);
    let localized = run_driver(&build.binary, &["locale"], &values);
    if localized.first().map(String::as_str) == Some("LOCALE_UNAVAILABLE") {
        eprintln!("de_DE.UTF-8 is unavailable on this host; locale independence not checked");
        return;
    }
    assert_eq!(&localized[1..], &plain[..], "locale changed the text");
    // 0.1f + 0.2f rounds to the binary32 nearest 0.3, which prints as 0.3.
    assert!(plain.contains(&"0.3".to_owned()));
}

#[test]
fn equally_close_candidates_choose_the_even_last_digit() {
    let build = build_driver("tie", Width::Binary64, &["-O2"]);
    // Exact: 1923784254117764 + 0.25 is representable at this magnitude.
    let value = -(1_923_784_254_117_764.0f64 + 0.25);
    let outputs = run_driver(&build.binary, &[], &[value.to_bits()]);
    assert_eq!(outputs, vec!["-1923784254117764.2".to_owned()]);
}
