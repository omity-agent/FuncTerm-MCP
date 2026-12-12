use super::collector::{Collector, ProcessingTime};
use anyhow::{Context as _, Result};
use core::cell::Cell;
use core::future::{Future, poll_fn};
use core::pin::pin;
use core::time::Duration;
use std::time::Instant;

tokio::task_local! {
    static ACTIVE: Span;
}
struct Span {
    collector: Collector,
    excluded: Cell<Duration>,
}
pub(crate) fn current() -> Option<Collector> {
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
pub(crate) fn blocking<T>(
    collector: Option<Collector>,
    operation: impl FnOnce() -> Result<T>,
) -> Result<T> {
    match collector {
        Some(active) => measure(active, true, operation)?,
        None => operation(),
    }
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
    let mut pinned = pin!(future);
    let output = poll_fn(|cx| {
        let polled = measure(collector.clone(), false, || pinned.as_mut().poll(cx))?;
        polled.map(Ok::<_, anyhow::Error>)
    })
    .await?;
    Ok((output, Some(collector.snapshot())))
}
