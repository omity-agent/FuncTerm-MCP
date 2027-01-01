mod archive;
mod directory;
mod registration;
mod shutdown;
mod views;
use self::views::TabSnapshot;
use super::BlockingExecutor;
use super::pty::ShellSession;
use crate::runtime::protocol::{OutputTokenizer, RequestRejected, ShellView, ViewResult};
use alloc::sync::{Arc, Weak};
use anyhow::{Context as _, Result};
pub(crate) use directory::TabDirectory;
use parking_lot::Mutex;
use std::sync::OnceLock;
use tokio_util::task::TaskTracker;
pub(super) struct Tab {
    id: String,
    directory: Weak<TabDirectory>,
    operation: Arc<tokio::sync::Mutex<()>>,
    blocking: BlockingExecutor,
    pub(super) tokenizer: Arc<OutputTokenizer>,
    pub(super) supervisors: TaskTracker,
    session: Mutex<Option<Arc<ShellSession>>>,
    closed: OnceLock<TabSnapshot>,
}
impl Tab {
    pub(super) fn new(
        id: String,
        directory: Weak<TabDirectory>,
        session: Arc<ShellSession>,
        blocking: BlockingExecutor,
        tokenizer: Arc<OutputTokenizer>,
        supervisors: TaskTracker,
    ) -> Self {
        Self {
            id,
            directory,
            operation: Arc::default(),
            blocking,
            tokenizer,
            supervisors,
            session: Mutex::new(Some(session)),
            closed: OnceLock::new(),
        }
    }
    pub(super) fn id(&self) -> &str {
        &self.id
    }
    pub(super) async fn with_operation<T>(
        self: &Arc<Self>,
        operation: impl FnOnce(&mut TabOperation) -> Result<T> + Send + 'static,
    ) -> Result<T>
    where
        T: Send + 'static,
    {
        let guard = Arc::clone(&self.operation).lock_owned().await;
        let tab = Arc::clone(self);
        self.blocking
            .run(move |permit| {
                let _guard = guard;
                operation(&mut TabOperation {
                    tab,
                    permit: Some(permit),
                })
            })
            .await
    }
    pub(super) fn closed_tab(&self) -> RequestRejected {
        directory::closed_tab(&self.id)
    }
    pub(super) fn record_closure(&self, session: &ShellSession) -> Result<()> {
        let snapshot = TabSnapshot::from_session(session);
        let mut live = self.session.lock();
        *live = None;
        let mut closed = snapshot?;
        closed.shell.alive = false;
        closed.shell.idle = true;
        let saved = self.closed.get_or_init(|| closed);
        drop(live);
        self.archive_tab(saved);
        Ok(())
    }
    fn snapshot(&self) -> Result<&TabSnapshot> {
        self.closed.get().context("closed Tab snapshot unavailable")
    }
    fn snapshot_view(&self) -> Result<ViewResult> {
        Ok(self.snapshot()?.clone().into_view())
    }
    fn snapshot_shell_view(&self) -> Result<ShellView> {
        Ok(self.snapshot()?.shell.clone())
    }
    pub(super) fn optional_session(&self) -> Option<Arc<ShellSession>> {
        self.session.lock().clone()
    }
    pub(super) fn observe_session<T>(&self, observe: impl FnOnce(&ShellSession) -> T) -> Option<T> {
        self.session.lock().as_deref().map(observe)
    }
    pub(super) fn has_session(&self) -> bool {
        self.session.lock().is_some()
    }
}
pub(super) struct TabOperation {
    tab: Arc<Tab>,
    permit: Option<tokio::sync::OwnedSemaphorePermit>,
}
impl TabOperation {
    pub(super) fn release_capacity(&mut self) {
        drop(self.permit.take());
    }
}
impl core::ops::Deref for TabOperation {
    type Target = Arc<Tab>;
    fn deref(&self) -> &Self::Target {
        &self.tab
    }
}
