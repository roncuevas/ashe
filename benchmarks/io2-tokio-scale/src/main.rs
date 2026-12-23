use std::time::Duration;
use tokio::runtime::Builder;
use tokio::task::JoinSet;
use tokio::time::Instant;

fn pct(values: &mut [u128], percentile: usize) -> u128 {
    values.sort_unstable();
    values[((values.len() - 1) * percentile) / 100]
}

fn main() {
    let n: usize = std::env::args()
        .nth(1)
        .expect("operation count")
        .parse()
        .unwrap();
    let rounds: usize = std::env::args()
        .nth(2)
        .unwrap_or_else(|| "25".into())
        .parse()
        .unwrap();
    let mut init_ns = Vec::with_capacity(rounds);
    let mut drop_ns = Vec::with_capacity(rounds);
    for _ in 0..rounds {
        let start = Instant::now();
        let runtime = Builder::new_current_thread().enable_time().build().unwrap();
        init_ns.push(start.elapsed().as_nanos());
        let start = Instant::now();
        drop(runtime);
        drop_ns.push(start.elapsed().as_nanos());
    }
    let runtime = Builder::new_current_thread().enable_time().build().unwrap();
    let mut elapsed_ns = Vec::with_capacity(rounds);
    let mut lag_ns = Vec::with_capacity(n * rounds);
    let mut max_pending = 0usize;
    for _ in 0..rounds {
        let round_start = Instant::now();
        let mut join = JoinSet::new();
        runtime.block_on(async {
            let deadline = Instant::now() + Duration::from_millis(2);
            for _ in 0..n {
                join.spawn(async move {
                    tokio::time::sleep_until(deadline).await;
                    Instant::now().duration_since(deadline).as_nanos()
                });
            }
            max_pending = max_pending.max(join.len());
            while let Some(value) = join.join_next().await {
                lag_ns.push(value.expect("task succeeds"));
            }
        });
        elapsed_ns.push(round_start.elapsed().as_nanos());
    }
    let total = elapsed_ns.iter().sum::<u128>();
    let tasks = n * rounds;
    assert_eq!(lag_ns.len(), tasks, "every timer task must complete once");
    println!(
        "n={n} rounds={rounds} tasks={tasks} runtime_create_p50_ns={} runtime_drop_p50_ns={} batch_p50_ns={} batch_p95_ns={} completion_lag_p50_ns={} completion_lag_p95_ns={} completion_lag_p99_ns={} throughput_ops_s={:.0} max_pending_tasks={max_pending} worker_threads=1",
        pct(&mut init_ns, 50),
        pct(&mut drop_ns, 50),
        pct(&mut elapsed_ns, 50),
        pct(&mut elapsed_ns.clone(), 95),
        pct(&mut lag_ns, 50),
        pct(&mut lag_ns.clone(), 95),
        pct(&mut lag_ns.clone(), 99),
        tasks as f64 / (total as f64 / 1e9)
    );
}
