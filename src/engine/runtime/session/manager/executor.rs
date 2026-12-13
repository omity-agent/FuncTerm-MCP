use alloc::sync::Arc;
use anyhow::{Context as _, Result};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
#[derive(Clone)]
pub(super) struct BlockingExecutor {
    permits: Arc<Semaphore>,
}
impl BlockingExecutor {
    pub(super) fn new(concurrency: usize) -> Self {
        Self {
            permits: Arc::new(Semaphore::new(concurrency)),
        }
    }
    pub(super) async fn run<T, F>(&self, operation: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(OwnedSemaphorePermit) -> Result<T> + Send + 'static,
    {
        let collector = crate::runtime::protocol::time_consumption::current();
        let permit = Arc::clone(&self.permits)
            .acquire_owned()
            .await
            .context("blocking executor is closed")?;
        tokio::task::spawn_blocking(move || {
            crate::runtime::protocol::time_consumption::blocking(collector, || operation(permit))
        })
        .await
        .context("blocking operation worker failed")?
    }
}
