//! `break` and `continue` abandon the expressions started inside the loop body:
//! their pending temporaries are released, those of expressions that enclose
//! the loop are not (issue #163).
//!
//! `returns` and `runs` execute the program as emitted, adding only the release
//! trace and the leak check. `completes` and `stops` drive suspension,
//! cancellation and frame destruction by rewriting the emitted IR.

mod common;
#[path = "common/cleanup_driver.rs"]
mod driver;

use driver::*;

/// `unsafe` value that leaves the enclosing loop with `exit` before it yields.
fn leave(exit: &str) -> String {
    format!(
        "unsafe {{\n            if true {{\n                {exit}\n            }}\n            0\n        }}"
    )
}

/// Two iterations of a `while` body that ends each time through `break` or
/// `continue` inside `statement`.
fn looping(statement: &str) -> String {
    format!(
        "fn run() -> Int {{
    var index = 0
    while index < 2 {{
        index = index + 1
        {statement}
    }}
    return 5
}}"
    )
}

#[test]
fn leaving_an_argument_releases_pending_temporaries() {
    // (statement, released by one abandoned evaluation)
    let cases: [(&str, &[&str]); 7] = [
        ("const n = one([1], LEAVE)", &["drop 1"]),
        ("const n = two([1], [2], LEAVE)", &["drop 2", "drop 1"]),
        ("const n = one([1], one([2], LEAVE))", &["drop 2", "drop 1"]),
        ("const n = one([1], unsafe { LEAVE })", &["drop 1"]),
        ("const n = boxed(Box(values: [1]), LEAVE)", &["drop 1"]),
        ("const n = [1][LEAVE]", &["drop 1"]),
        ("const n = held(Holder.full([1]), LEAVE)", &["drop 1"]),
    ];
    for exit in ["break", "continue"] {
        for (statement, drops) in cases {
            let statement = statement.replace("LEAVE", &leave(exit));
            let iterations = if exit == "break" { 1 } else { 2 };
            let mut trace = drops.repeat(iterations);
            trace.push("5");
            returns(&looping(&statement), &trace);
        }
    }
}

#[test]
fn leaving_an_expression_keeps_the_temporaries_outside_the_loop() {
    // The inner loop is inside an argument of `one([1], ..)`.
    for (exit, inner) in [("break", 1), ("continue", 2)] {
        let body = format!("const n = one([2], {})", leave(exit));
        let mut trace = vec!["drop 2"; inner];
        trace.extend(["drop 1", "4"]);
        returns(
            &format!(
                "fn run() -> Int {{
    return one([1], unsafe {{
        var index = 0
        while index < 2 {{
            index = index + 1
            {body}
        }}
        3
    }})
}}"
            ),
            &trace,
        );
    }
}

#[test]
fn nested_loops_release_only_what_the_inner_body_started() {
    let inner = format!("const n = one([2], {})", leave("break"));
    returns(
        &format!(
            "fn run() -> Int {{
    var outer = 0
    while outer < 2 {{
        outer = outer + 1
        const kept = one([1], unsafe {{
            var index = 0
            while index < 2 {{
                index = index + 1
                {inner}
            }}
            0
        }})
    }}
    return 5
}}"
        ),
        &["drop 2", "drop 1", "drop 2", "drop 1", "5"],
    );
}

#[test]
fn temporaries_are_released_before_the_bindings_as_on_return() {
    let body = "const kept = [3]
        const n = one([1], unsafe {
            const inner = [2]
            if true {
                break
            }
            0
        })";
    returns(&looping(body), &["drop 1", "drop 2", "drop 3", "5"]);
}

#[test]
fn every_loop_form_releases_what_it_abandons() {
    let leave_break = leave("break");
    let leave_continue = leave("continue");
    // The snapshot outlives the temporaries of its body and is released once.
    returns(
        &format!(
            "fn run() -> Int {{
    for value in [7] {{
        const n = two([1], [2], {leave_break})
    }}
    return 5
}}"
        ),
        &["drop 2", "drop 1", "drop 7", "5"],
    );
    returns(
        &format!(
            "fn run() -> Int {{
    for value in [7, 8] {{
        const n = one([1], {leave_continue})
    }}
    return 5
}}"
        ),
        &["drop 1", "drop 1", "drop 7", "5"],
    );
    returns(
        &format!(
            "fn run() -> Int {{
    for value in 0..<2 {{
        const n = one([1], {leave_continue})
    }}
    return 5
}}"
        ),
        &["drop 1", "drop 1", "5"],
    );
    returns(
        &format!(
            "fn run() -> Int {{
    var index = 0
    do {{
        index = index + 1
        const n = one([1], {leave_continue})
    }} while index < 2
    return 5
}}"
        ),
        &["drop 1", "drop 1", "5"],
    );
    // An exit in a loop condition belongs to the enclosing loop.
    returns(
        &format!(
            "fn run() -> Int {{
    var index = 0
    while index < 1 {{
        index = index + 1
        while one([2], {leave_break}) > 0 {{
            index = index + 1
        }}
    }}
    return 5
}}"
        ),
        &["drop 2", "5"],
    );
}

#[test]
fn owned_strings_and_partly_built_values_are_released() {
    let leave_break = leave("break");
    returns(
        &looping(&format!("const n = text(\"s\\(index)\", {leave_break})")),
        &["drop '1'", "drop 's1'", "5"],
    );
    returns(
        &looping(
            "const nested = [[1], unsafe {
            if true {
                break
            }
            [2]
        }]",
        ),
        &["drop 1", "5"],
    );
}

const SUSPENDED_EXIT: &str = "async fn work() -> Int {
    var index = 0
    while index < 2 {
        index = index + 1
        const n = one([1], unsafe {
            const x = await ready()
            if x > 0 {
                continue
            }
            0
        })
    }
    return await ready()
}";

#[test]
fn an_exit_after_a_suspension_releases_each_temporary_once() {
    completes(SUSPENDED_EXIT, &["drop 1", "drop 1"]);
    stops(SUSPENDED_EXIT, 0, &[], &["drop 1"]);
    stops(SUSPENDED_EXIT, 1, &["drop 1"], &["drop 1"]);
    stops(SUSPENDED_EXIT, 2, &["drop 1", "drop 1"], &[]);

    let outer_survives = "async fn work() -> Int {
    return one([1], unsafe {
        while true {
            const n = one([2], unsafe {
                if true {
                    break
                }
                0
            })
        }
        await ready()
    })
}";
    completes(outer_survives, &["drop 2", "drop 1"]);
    stops(outer_survives, 0, &["drop 2"], &["drop 1"]);
}

#[test]
fn a_joined_taskgroup_inside_the_abandoned_expression_releases_its_child_first() {
    let work = "async fn work() -> Int {
    var index = 0
    while index < 1 {
        index = index + 1
        const n = one([1], unsafe {
            taskgroup {
                async const child = numbers()
            }
            if true {
                break
            }
            0
        })
    }
    return await ready()
}";
    completes(work, &["drop 70", "drop 1"]);
    // The loop is left before the only suspension of `work`.
    stops(work, 0, &["drop 70", "drop 1"], &[]);
}

#[test]
fn the_real_runtime_releases_abandoned_temporaries() {
    // `runs` awaits `run` through the runtime with no IR driving.
    let functions = SUSPENDED_EXIT.replace("fn work()", "fn run()");
    runs(&functions, &["drop 1", "drop 1", "7"]);
}

#[test]
fn a_taskgroup_around_the_loop_keeps_its_children() {
    let work = "async fn work() -> Int {
    taskgroup {
        async const child = numbers()
        var index = 0
        while index < 2 {
            index = index + 1
            const n = one([index], unsafe {
                if true {
                    continue
                }
                0
            })
        }
        const values = await child
    }
    return await ready()
}";
    completes(work, &["drop 1", "drop 2", "drop 70"]);
}

#[test]
fn a_childless_taskgroup_left_by_the_exit_releases_its_temporaries() {
    let body = format!(
        "taskgroup {{
            const n = one([1], {})
        }}",
        leave("break")
    );
    let functions = looping(&body).replace("fn run()", "async fn run()");
    runs(&functions, &["drop 1", "5"]);
}

#[test]
fn exits_after_caught_and_propagated_errors_release_each_temporary_once() {
    let fail = "fn fail() throws Failure -> Int {
    throw Failure.failed()
}
";
    let leave_break = leave("break");
    let in_catch = looping(&format!(
        "do {{
            const x = try fail()
        }} catch error {{
            const n = one([1], {leave_break})
        }}"
    ));
    returns(&format!("{fail}{in_catch}"), &["drop 1", "5"]);
    // The error leaves the loop: everything it started is released.
    returns(
        &format!(
            "{fail}fn run() -> Int {{
    do {{
        var index = 0
        while index < 1 {{
            index = index + 1
            const n = two([1], [2], try fail())
        }}
    }} catch error {{
    }}
    return 5
}}"
        ),
        &["drop 2", "drop 1", "5"],
    );
}
