use std::time::Instant;

pub(crate) fn start() -> Option<Instant> {
    std::env::var_os("ASHE_PROFILE_TIMINGS").map(|_| Instant::now())
}

pub(crate) fn record(stage: &str, started: Option<Instant>) {
    if let Some(started) = started {
        eprintln!(
            "ASHE_PROFILE_STAGE\t{stage}\t{}",
            started.elapsed().as_nanos()
        );
    }
}
