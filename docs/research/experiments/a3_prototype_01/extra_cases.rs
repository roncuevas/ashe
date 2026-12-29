
// Cases for A3-PROTOTYPE-01. `run.sh` appends them to
// crates/ashe-cli/tests/async_temporary_cleanup.rs; they describe main's behaviour.

#[test]
fn proto_many_consumed_futures_then_cancel() {
    let work = "async fn work() -> Int {
    const a = await zero()
    const b = await zero()
    const c = await zero()
    return one([1], await ready()) + a + b + c
}";
    completes(work, &["drop 1"]);
    stops(work, 0, &[], &[]);
    stops(work, 3, &[], &["drop 1"]);
}

#[test]
fn proto_branches_retire_independently() {
    for flag in ["true", "false"] {
        let work = format!(
            "async fn work() -> Int {{
    var total = 0
    if {flag} {{
        total = one([1], await ready())
    }} else {{
        total = one([2], await ready())
    }}
    return total + await ready()
}}"
        );
        let drop = if flag == "true" { "drop 1" } else { "drop 2" };
        completes(&work, &[drop]);
        stops(&work, 0, &[], &[drop]);
        stops(&work, 1, &[drop], &[]);
    }
}

#[test]
fn proto_loop_reuses_owners_across_iterations() {
    let work = "async fn work() -> Int {
    var index = 0
    while index < 3 {
        const kept = one([1], await ready())
        const other = await numbers()
        index = index + 1
    }
    return await ready()
}";
    completes(
        work,
        &["drop 1", "drop 70", "drop 1", "drop 70", "drop 1", "drop 70"],
    );
    stops(work, 0, &[], &["drop 1"]);
}

#[test]
fn proto_nested_awaits_and_bound_futures() {
    let work = "async fn work() -> Int {
    const pending = ready()
    const inner = await sink([1, await zero()])
    const later = await sink([2, await pending])
    return inner + later
}";
    completes(work, &["drop 1", "drop 2"]);
    stops(work, 0, &[], &[]);
}

#[test]
fn proto_suspension_after_a_caught_error() {
    let work = "async fn work() -> Int {
    const kept = [3]
    do {
        const value = one([1], try await failing())
    } catch error {
    }
    const again = one([2], await ready())
    return await sink([4])
}";
    completes(work, &["drop 1", "drop 2", "drop 4", "drop 3"]);
    stops(work, 1, &["drop 1"], &["drop 2", "drop 3"]);
}
