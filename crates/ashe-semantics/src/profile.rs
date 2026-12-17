use std::{cell::RefCell, collections::BTreeMap, env, rc::Rc, time::Instant};

#[derive(Clone, Default)]
pub(super) struct Profile {
    elapsed_ns: Option<Rc<RefCell<BTreeMap<&'static str, u128>>>>,
}

impl Profile {
    pub(super) fn new() -> Self {
        Self {
            elapsed_ns: env::var_os("ASHE_PROFILE_TIMINGS")
                .is_some()
                .then(Rc::default),
        }
    }

    pub(super) fn start(&self) -> Option<Instant> {
        self.elapsed_ns.as_ref().map(|_| Instant::now())
    }

    pub(super) fn record(&self, stage: &'static str, started: Option<Instant>) {
        let Some(started) = started else {
            return;
        };
        if let Some(elapsed_ns) = &self.elapsed_ns {
            *elapsed_ns.borrow_mut().entry(stage).or_default() += started.elapsed().as_nanos();
        }
    }

    pub(super) fn report(&self) {
        let Some(elapsed_ns) = &self.elapsed_ns else {
            return;
        };
        for (stage, elapsed) in elapsed_ns.borrow().iter() {
            eprintln!("ASHE_PROFILE_STAGE\t{stage}\t{elapsed}");
        }
    }
}
