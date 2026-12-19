use core::time::Duration;
const NANOS_PER_MILLISECOND: u128 = 1_000_000;
const NANOS_PER_SECOND: u128 = 1_000_000_000;
const NANOS_PER_MINUTE: u128 = 60 * NANOS_PER_SECOND;
const DECIMAL_SCALE: u128 = 100;
const DECIMAL_WIDTH: usize = 2;
pub(super) fn adaptive(duration: Duration) -> String {
    let nanoseconds = duration.as_nanos();
    if nanoseconds < NANOS_PER_SECOND {
        milliseconds(duration)
    } else if nanoseconds < NANOS_PER_MINUTE {
        scaled(duration, NANOS_PER_SECOND, "s")
    } else {
        scaled(duration, NANOS_PER_MINUTE, "min")
    }
}
pub(super) fn milliseconds(duration: Duration) -> String {
    scaled(duration, NANOS_PER_MILLISECOND, "ms")
}
#[expect(
    clippy::integer_division,
    reason = "round the entire Duration range to hundredths without floating-point precision loss"
)]
fn scaled(duration: Duration, nanoseconds_per_unit: u128, suffix: &str) -> String {
    let rounded =
        (duration.as_nanos() * DECIMAL_SCALE + nanoseconds_per_unit / 2) / nanoseconds_per_unit;
    let whole = rounded / DECIMAL_SCALE;
    let fraction = rounded % DECIMAL_SCALE;
    format!("{whole}.{fraction:0DECIMAL_WIDTH$}{suffix}")
}
use alloc::sync::Arc;
use anyhow::{Context as _, Result};
use core::sync::atomic::{AtomicU64, Ordering};
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) struct ProcessingTime {
    pub(crate) poll_ns: u64,
    pub(crate) blocking_ns: u64,
}
impl ProcessingTime {
    pub(crate) fn merge_current(&self) -> Result<()> {
        if let Some(collector) = current() {
            add(&collector.0.polls, self.poll_ns)?;
            add(&collector.0.workers, self.blocking_ns)?;
        }
        Ok(())
    }
}
#[derive(Clone, Default)]
struct Collector(Arc<Counters>);
#[derive(Default)]
struct Counters {
    polls: AtomicU64,
    workers: AtomicU64,
}
impl Collector {
    async fn poll_future<F>(&self, future: F) -> Result<F::Output>
    where
        F: Future,
    {
        let mut pinned = pin!(future);
        poll_fn(|cx| {
            let polled = measure(self.clone(), false, || pinned.as_mut().poll(cx))?;
            polled.map(Ok::<_, anyhow::Error>)
        })
        .await
    }
    fn record(&self, elapsed: Duration, worker: bool) -> Result<()> {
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
    fn snapshot(&self) -> ProcessingTime {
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
use core::cell::Cell;
use core::future::{Future, poll_fn};
use core::pin::pin;
use std::time::Instant;
tokio::task_local! {
    static ACTIVE: Span;
}
struct Span {
    collector: Collector,
    excluded: Cell<Duration>,
}
fn current() -> Option<Collector> {
    ACTIVE.try_with(|span| span.collector.clone()).ok()
}
fn measure<T>(collector: Collector, worker: bool, operation: impl FnOnce() -> T) -> Result<T> {
    let span = Span {
        collector,
        excluded: Cell::default(),
    };
    ACTIVE.sync_scope(span, || {
        let started = Instant::now();
        let output = operation();
        let elapsed = started.elapsed();
        ACTIVE.with(|active| {
            let processing = elapsed
                .checked_sub(active.excluded.get())
                .context("excluded time exceeds processing span")?;
            active.collector.record(processing, worker)?;
            Ok(output)
        })
    })
}
pub(crate) async fn blocking<T>(operation: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T>
where
    T: Send + 'static,
{
    let collector = current();
    tokio::task::spawn_blocking(move || match collector {
        Some(active) => measure(active, true, operation)?,
        None => operation(),
    })
    .await
    .context("blocking operation worker failed")?
}
pub(crate) fn exclude<T>(operation: impl FnOnce() -> T) -> Result<T> {
    let Ok(started) = ACTIVE.try_with(|_| Instant::now()) else {
        return Ok(operation());
    };
    let output = operation();
    let elapsed = started.elapsed();
    ACTIVE.with(|span| {
        span.excluded.set(
            span.excluded
                .get()
                .checked_add(elapsed)
                .context("excluded processing time overflow")?,
        );
        Ok(output)
    })
}
pub(crate) async fn capture<F>(
    enabled: bool,
    future: F,
) -> Result<(F::Output, Option<ProcessingTime>)>
where
    F: Future,
{
    if !enabled {
        return Ok((future.await, None));
    }
    let collector = Collector::default();
    let output = collector.poll_future(future).await?;
    Ok((output, Some(collector.snapshot())))
}
pub(crate) fn inherit<T>(
    future: impl Future<Output = Result<T>>,
) -> impl Future<Output = Result<T>> {
    let collector = current();
    async move {
        match collector {
            Some(active) => active.poll_future(future).await?,
            None => future.await,
        }
    }
}
