//! Runtime-level checks for the Float64 text layout (docs/FLOAT64_TEXT_FORMAT.md).
//!
//! The C driver calls `ashe_float64_text` on bit patterns read from stdin. The
//! checks here are independent of Ryu: round-trip, minimal digit count against
//! Rust's shortest formatting, and the layout rules themselves.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const DRIVER: &str = r#"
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

const RUNTIME_SOURCES: [&str; 2] = [
    include_str!("../src/commands/float_text/vendor/ryu/ryu_d2s.c"),
    include_str!("../src/commands/float_text/ashe_float_text.c"),
];

struct Build {
    _root: PathBuf,
    binary: PathBuf,
}

fn build_driver(name: &str, extra_flags: &[&str]) -> Build {
    let root = std::env::temp_dir().join(format!("ashe-float-text-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("create float text build directory");
    let runtime = root.join("runtime.c");
    std::fs::write(
        &runtime,
        format!("{}\n{}", RUNTIME_SOURCES[0], RUNTIME_SOURCES[1]),
    )
    .expect("write float text runtime");
    let driver = root.join("driver.c");
    std::fs::write(&driver, DRIVER).expect("write float text driver");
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

fn vectors() -> Vec<u64> {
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

/// Significant digits and decimal exponent of Rust's shortest representation.
fn shortest_digits(value: f64) -> (usize, i32) {
    let text = format!("{value:e}");
    let (mantissa, exponent) = text.split_once('e').expect("scientific text");
    let digits = mantissa.trim_start_matches('-').replace('.', "");
    (digits.len(), exponent.parse().expect("exponent"))
}

/// Checks one output against the approved layout rules, independently of Ryu.
fn check_layout(bits: u64, text: &str) -> Result<(), String> {
    let value = f64::from_bits(bits);
    if value.is_nan() {
        return (text == "nan")
            .then_some(())
            .ok_or_else(|| format!("NaN printed as {text}"));
    }
    if value.is_infinite() {
        let expected = if value < 0.0 { "-inf" } else { "inf" };
        return (text == expected)
            .then_some(())
            .ok_or_else(|| format!("{value} printed as {text}"));
    }
    let negative = value.is_sign_negative();
    if value == 0.0 {
        let expected = if negative { "-0.0" } else { "0.0" };
        return (text == expected)
            .then_some(())
            .ok_or_else(|| format!("zero printed as {text}"));
    }
    let body = text.strip_prefix('-').unwrap_or(text);
    if text.starts_with('-') != negative {
        return Err(format!("sign mismatch for {text}"));
    }
    let (digit_count, decimal_exponent) = shortest_digits(value);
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
    let round_tripped: f64 = text.parse().map_err(|_| format!("{text} does not parse"))?;
    if round_tripped.to_bits() != bits {
        return Err(format!("{text} does not round-trip"));
    }
    Ok(())
}

fn check_all(binary: &Path, args: &[&str]) {
    let values = vectors();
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
            check_layout(*bits, text)
                .err()
                .map(|error| format!("{bits:#018x} {:e}: {error}", f64::from_bits(*bits)))
        })
        .take(10)
        .collect();
    assert!(failures.is_empty(), "layout violations: {failures:#?}");
}

#[test]
fn layout_matches_policy_for_generated_and_edge_vectors() {
    let build = build_driver("release", &["-O2"]);
    check_all(&build.binary, &[]);
}

#[test]
fn layout_is_stable_under_address_and_undefined_sanitizers() {
    let build = build_driver(
        "sanitized",
        &[
            "-O1",
            "-fsanitize=address,undefined",
            "-fno-sanitize-recover=undefined",
            "-fno-omit-frame-pointer",
        ],
    );
    check_all(&build.binary, &[]);
}

#[test]
fn output_does_not_depend_on_locale() {
    let build = build_driver("locale", &["-O2"]);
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
fn equally_close_candidates_choose_the_even_last_digit() {
    let build = build_driver("tie", &["-O2"]);
    // Exact: 1923784254117764 + 0.25 is representable at this magnitude.
    let value = -(1_923_784_254_117_764.0f64 + 0.25);
    let outputs = run_driver(&build.binary, &[], &[value.to_bits()]);
    assert_eq!(outputs, vec!["-1923784254117764.2".to_owned()]);
}
