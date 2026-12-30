//! `break` and `continue` leave a taskgroup like `return` does: its children
//! are cancelled, run to completion and destroyed before anything they could
//! use is released (issue #167).
//!
//! `runs` executes the program as emitted, adding only the release trace and
//! the leak check. `completes` and `stops` drive cancellation and destruction
//! by rewriting the emitted IR.

mod common;
#[path = "common/cleanup_driver.rs"]
mod driver;

use driver::*;

/// Two iterations of a loop whose body is a taskgroup that ends by `exit`.
fn looping(children: &str, exit: &str) -> String {
    format!(
        "async fn run() -> Int {{
    var index = 0
    while index < 2 {{
        index = index + 1
        taskgroup {{
            {children}
            if true {{
                {exit}
            }}
        }}
    }}
    return 5
}}"
    )
}

#[test]
fn leaving_a_group_finishes_its_children_once() {
    // (children, releases of one abandoned group)
    let cases: [(&str, &[&str]); 5] = [
        ("async const c = ready()", &[]),
        ("async const c = numbers()", &["drop 70"]),
        (
            "async const c = numbers()\n            async const d = label()",
            &["drop 70"],
        ),
        ("task { const v = await numbers() }", &["drop 70"]),
        (
            "async const c = numbers()\n            const kept = [3]",
            &["drop 70", "drop 3"],
        ),
    ];
    for exit in ["break", "continue"] {
        for (children, drops) in cases {
            let mut trace = drops.repeat(if exit == "break" { 1 } else { 2 });
            trace.push("5");
            runs(&looping(children, exit), &trace);
        }
    }
}

#[test]
fn a_child_already_awaited_is_released_once() {
    let children = "async const c = numbers()
            const seen = await c";
    for exit in ["break", "continue", "return 5"] {
        let iterations = if exit == "continue" { 2 } else { 1 };
        let mut trace = ["drop 70"].repeat(iterations);
        trace.push("5");
        runs(&looping(children, exit), &trace);
    }
}

#[test]
fn children_finish_before_the_values_they_were_given() {
    let children = "const values = [4]
            async const c = sink(values)";
    runs(&looping(children, "break"), &["drop 4", "5"]);
}

#[test]
fn every_loop_form_leaves_its_group() {
    for (head, tail) in [
        ("for value in [1, 2] {", "}"),
        ("for value in \"ab\" {", "}"),
        ("for value in 0..<2 {", "}"),
    ] {
        let functions = format!(
            "async fn run() -> Int {{
    {head}
        taskgroup {{
            async const c = numbers()
            if true {{
                break
            }}
        }}
    {tail}
    return 5
}}"
        );
        // Only the array snapshot is a traced allocation besides the child's.
        let trace: &[&str] = if head.contains("[1, 2]") {
            &["drop 70", "drop 1", "5"]
        } else {
            &["drop 70", "5"]
        };
        runs(&functions, trace);
    }
    runs(
        "async fn run() -> Int {
    var index = 0
    do {
        index = index + 1
        taskgroup {
            async const c = numbers()
            switch Holder.full([8]) {
            case .full(values):
                continue
            }
        }
    } while index < 2
    return 5
}",
        &["drop 70", "drop 8", "drop 70", "drop 8", "5"],
    );
}

#[test]
fn a_group_around_the_loop_is_not_left() {
    let functions = "async fn run() -> Int {
    taskgroup {
        async const c = numbers()
        var index = 0
        while index < 2 {
            index = index + 1
            const kept = [index]
            if true {
                continue
            }
        }
        const v = await c
    }
    return 5
}";
    runs(functions, &["drop 1", "drop 2", "drop 70", "5"]);
}

#[test]
fn abandoned_temporaries_follow_the_children() {
    let functions = "async fn run() -> Int {
    var index = 0
    while index < 1 {
        index = index + 1
        const kept = [3]
        const n = one([1], unsafe {
            taskgroup {
                async const c = numbers()
                if true {
                    break
                }
            }
            0
        })
    }
    return 5
}";
    runs(functions, &["drop 70", "drop 1", "drop 3", "5"]);
}

#[test]
fn leaving_after_a_suspension_survives_cancellation_and_destruction() {
    let work = "async fn work() -> Int {
    var index = 0
    while index < 1 {
        index = index + 1
        taskgroup {
            async const c = numbers()
            const x = await ready()
            if x > 0 {
                break
            }
        }
    }
    return await ready()
}";
    completes(work, &["drop 70"]);
    stops(work, 0, &[], &["drop 70"]);
    stops(work, 1, &["drop 70"], &[]);
}
