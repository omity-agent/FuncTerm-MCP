use alloc::sync::Arc;
use anyhow::{Context as _, Result};
use core::sync::atomic::{AtomicU64, Ordering};
use core::time::Duration;
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) struct ProcessingTime {
    pub(crate) poll_ns: u64,
    pub(crate) blocking_ns: u64,
}
impl ProcessingTime {
    pub(crate) fn merge_current(&self) -> Result<()> {
        if let Some(collector) = super::current() {
            add(&collector.0.polls, self.poll_ns)?;
            add(&collector.0.workers, self.blocking_ns)?;
        }
        Ok(())
    }
}
#[derive(Clone, Default)]
pub(crate) struct Collector(Arc<Counters>);
#[derive(Default)]
struct Counters {
    polls: AtomicU64,
    workers: AtomicU64,
}
impl Collector {
    pub(super) fn record(&self, elapsed: Duration, worker: bool) -> Result<()> {
        let nanos = u64::try_from(elapsed.as_nanos()).context("processing duration overflow")?;
        add(
            if worker {
                &self.0.workers
            } else {
                &self.0.polls
            },
            nanos,
        )
    }
    pub(super) fn snapshot(&self) -> ProcessingTime {
        ProcessingTime {
            poll_ns: self.0.polls.load(Ordering::Relaxed),
            blocking_ns: self.0.workers.load(Ordering::Relaxed),
        }
    }
}
fn add(counter: &AtomicU64, nanos: u64) -> Result<()> {
    counter
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
            value.checked_add(nanos)
        })
        .map_err(|value| anyhow::anyhow!("processing time counter overflow: {value}"))?;
    Ok(())
}
