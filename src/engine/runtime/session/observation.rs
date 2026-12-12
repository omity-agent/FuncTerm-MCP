use crate::runtime::protocol::time_consumption::exclude;
use alloc::sync::Arc;
use anyhow::{Context as _, Result, bail};
use core::time::Duration;
use event_listener::{Event, Listener as _};
use notify::{RecommendedWatcher, RecursiveMode, Watcher as _};
use parking_lot::Mutex;
use std::{path::Path, time::Instant};
pub(crate) struct PathWatch {
    events: PathEvents,
    watcher: RecommendedWatcher,
}
#[derive(Clone, Default)]
pub(crate) struct PathEvents(Arc<Signal>);
#[derive(Default)]
struct Signal {
    failure: Mutex<Option<String>>,
    changed: Event,
}
impl PathWatch {
    pub(crate) fn file(path: &Path) -> Result<Self> {
        let parent = path.parent().context("watched path has no parent")?;
        let name = path
            .file_name()
            .context("watched path has no filename")?
            .to_owned();
        Self::new(parent, RecursiveMode::NonRecursive, move |event| {
            event
                .paths
                .iter()
                .any(|entry| entry.file_name() == Some(name.as_os_str()))
        })
    }
    pub(super) fn new(
        directory: &Path,
        mode: RecursiveMode,
        relevant: impl Fn(&notify::Event) -> bool + Send + 'static,
    ) -> Result<Self> {
        let events = PathEvents::default();
        let observed = Arc::clone(&events.0);
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            match event {
                Ok(change)
                    if !change.need_rescan() && !change.paths.is_empty() && !relevant(&change) =>
                {
                    return;
                }
                Ok(_) => {}
                Err(error) => *observed.failure.lock() = Some(error.to_string()),
            }
            observed.changed.notify(usize::MAX);
        })
        .context("failed to create filesystem watcher")?;
        let mut watch = Self { events, watcher };
        watch.watch(directory, mode)?;
        Ok(watch)
    }
    pub(super) fn watch(&mut self, directory: &Path, mode: RecursiveMode) -> Result<()> {
        self.watcher
            .watch(directory, mode)
            .with_context(|| format!("failed to watch directory {}", directory.display()))
    }
    pub(crate) fn events(&self) -> PathEvents {
        self.events.clone()
    }
    pub(super) fn unwatch(&mut self, path: &Path) -> Result<()> {
        self.watcher
            .unwatch(path)
            .with_context(|| format!("failed to release filesystem watch on {}", path.display()))
    }
}
impl PathEvents {
    pub(super) fn notify(&self) {
        self.0.changed.notify(usize::MAX);
    }
    pub(super) async fn wait(
        &self,
        limit: Duration,
        mut ready: impl FnMut() -> Result<bool>,
    ) -> Result<bool> {
        wait_until(&self.0.changed, limit, || self.ready(&mut ready)).await
    }
    fn ready(&self, ready: &mut impl FnMut() -> Result<bool>) -> Result<bool> {
        if ready()? {
            return Ok(true);
        }
        if let Some(message) = self.0.failure.lock().as_deref() {
            bail!("filesystem watcher failed: {message}");
        }
        Ok(false)
    }
    pub(crate) fn wait_blocking(
        &self,
        limit: Duration,
        mut ready: impl FnMut() -> Result<bool>,
    ) -> Result<bool> {
        let started = Instant::now();
        loop {
            let listener = self.0.changed.listen();
            if self.ready(&mut ready)? {
                return Ok(true);
            }
            let Some(remaining) = limit.checked_sub(started.elapsed()) else {
                return Ok(false);
            };
            if exclude(|| listener.wait_timeout(remaining))?.is_none() {
                return self.ready(&mut ready);
            }
        }
    }
}
pub(super) async fn wait_until(
    changed: &Event,
    limit: Duration,
    mut ready: impl FnMut() -> Result<bool>,
) -> Result<bool> {
    if limit.is_zero() {
        return ready();
    }
    let waiting = async {
        loop {
            let listener = changed.listen();
            if ready()? {
                return Ok(true);
            }
            listener.await;
        }
    };
    match tokio::time::timeout(limit, waiting).await {
        Ok(result) => result,
        Err(_elapsed) => ready(),
    }
}
pub(crate) fn wait_for_path(path: &Path, limit: Duration) -> Result<bool> {
    if path.try_exists()? {
        return Ok(true);
    }
    if limit.is_zero() {
        return Ok(false);
    }
    let parent = path.parent().context("watched path has no parent")?;
    fs_err::create_dir_all(parent)?;
    let watch = PathWatch::file(path)?;
    watch.events.wait_blocking(limit, || Ok(path.try_exists()?))
}
