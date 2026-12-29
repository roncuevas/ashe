//! A caught error releases only what the `do` block started: the temporaries of
//! expressions around it are still in use (issue #166).
//!
//! `returns` and `runs` execute the program as emitted, adding only the release
//! trace and the leak check. `completes` and `stops` drive suspension and frame
//! destruction by rewriting the emitted IR.

mod common;
#[path = "common/cleanup_driver.rs"]
mod driver;

use driver::*;

const FAIL: &str = "fn fail() throws Failure -> Int {
    throw Failure.failed()
}
async fn later() throws Failure -> Int {
    const x = await ready()
    throw Failure.failed()
}
";

/// `unsafe` value that runs `body` under a `do` with an empty `catch`, then
/// yields 2.
fn recovering(body: &str) -> String {
    format!(
        "unsafe {{
        do {{
            {body}
        }} catch error {{
        }}
        2
    }}"
    )
}

/// `run` returns `expression`.
fn returning(expression: &str) -> String {
    format!("{FAIL}fn run() -> Int {{\n    return {expression}\n}}")
}

#[test]
fn recovery_inside_an_argument_keeps_the_temporaries_outside_it() {
    // (expression with RECOVER, result, releases after the call)
    let cases: [(&str, &str, &[&str]); 7] = [
        ("one([1], RECOVER)", "3", &["drop 1"]),
        ("two([1], [2], RECOVER)", "5", &["drop 2", "drop 1"]),
        ("one([1], one([2], RECOVER))", "5", &["drop 2", "drop 1"]),
        ("text(\"s\\(1)\", RECOVER)", "2", &["drop '1'", "drop 's1'"]),
        ("boxed(Box(values: [1]), RECOVER)", "3", &["drop 1"]),
        ("held(Holder.full([1]), RECOVER)", "2", &["drop 1"]),
        ("[1, 2][RECOVER - 1]", "2", &["drop 1"]),
    ];
    for body in ["const x = try fail()", "throw Failure.failed()"] {
        for (expression, result, drops) in cases {
            let mut trace = drops.to_vec();
            trace.push(result);
            returns(
                &returning(&expression.replace("RECOVER", &recovering(body))),
                &trace,
            );
        }
    }
}

#[test]
fn what_the_do_block_started_is_released_on_the_way_to_catch() {
    let body = "const kept = [3]
            const n = two([4], [5], try fail())";
    returns(
        &returning(&format!("one([1], {})", recovering(body))),
        &["drop 5", "drop 4", "drop 3", "drop 1", "3"],
    );
}

#[test]
fn nested_recovery_releases_one_level_at_a_time() {
    let inner = format!(
        "const n = one([2], {})
            const m = one([3], try fail())",
        recovering("const x = try fail()")
    );
    returns(
        &returning(&format!("one([1], {})", recovering(&inner))),
        &["drop 2", "drop 3", "drop 1", "3"],
    );
    // An error rethrown from a `catch` reaches the outer one.
    let rethrow = "const n = one([2], unsafe {
                do {
                    const x = try fail()
                } catch error {
                    const m = one([3], try fail())
                }
                0
            })";
    returns(
        &returning(&format!("one([1], {})", recovering(rethrow))),
        &["drop 3", "drop 2", "drop 1", "3"],
    );
}

#[test]
fn errors_leaving_the_function_release_every_temporary() {
    returns(
        &format!(
            "{FAIL}fn inner() throws Failure -> Int {{
    return one([1], unsafe {{
        const n = one([2], try fail())
        0
    }})
}}
fn run() -> Int {{
    return one([9], {})
}}",
            recovering("const x = try inner()")
        ),
        &["drop 2", "drop 1", "drop 9", "11"],
    );
}

#[test]
fn recovery_in_loops_and_switches_keeps_outer_temporaries() {
    let body = format!(
        "fn run() -> Int {{
    var total = 0
    for value in [7, 8] {{
        total = total + one([value], {})
    }}
    for letter in \"ab\" {{
        total = total + one([1], {})
    }}
    switch Holder.full([4]) {{
    case .full(values):
        total = total + one([2], {})
    }}
    return total
}}",
        recovering("const x = try fail()"),
        recovering("const x = try fail()"),
        recovering("const x = try fail()"),
    );
    returns(
        &format!("{FAIL}{body}"),
        &[
            "drop 7", "drop 8", "drop 7", "drop 1", "drop 1", "drop 2", "drop 4", "29",
        ],
    );
}

#[test]
fn recovery_from_a_suspended_call_keeps_outer_temporaries() {
    let work = format!(
        "{FAIL}async fn work() -> Int {{
    return one([1], {})
}}",
        recovering("const x = try await later()")
    );
    completes(&work, &["drop 1"]);
    stops(&work, 0, &[], &["drop 1"]);
}

#[test]
fn recovery_inside_a_taskgroup_keeps_outer_temporaries() {
    let functions = format!(
        "{FAIL}async fn run() -> Int {{
    return one([1], unsafe {{
        do {{
            taskgroup {{
                async const child = numbers()
                const n = one([2], try fail())
            }}
        }} catch error {{
        }}
        2
    }})
}}"
    );
    runs(&functions, &["drop 70", "drop 2", "drop 1", "3"]);
}

#[test]
fn values_transferred_before_the_error_are_not_released_again() {
    // `taken` moves into the outer call before the `do`, `inner` into a call inside it.
    let body = "const inner = [3]
            const n = one(inner, 0)
            const m = two([4], [5], try fail())";
    returns(
        &format!(
            "{FAIL}fn run() -> Int {{
    const taken = [1]
    return one(taken, {})
}}",
            recovering(body)
        ),
        &["drop 3", "drop 5", "drop 4", "drop 1", "3"],
    );
}

#[test]
fn recovery_in_a_generic_function_keeps_outer_temporaries() {
    returns(
        &format!(
            "{FAIL}fn last<T>(_ values: own Array<T>, _ x: Int) -> Int {{
    return x
}}
fn generic<T: Copyable>(_ value: copy T) -> Int {{
    return last([value], {})
}}
fn run() -> Int {{
    return generic(1) + generic(\"s\")
}}",
            recovering("const x = try fail()")
        ),
        &["drop 1", "drop array", "4"],
    );
}
