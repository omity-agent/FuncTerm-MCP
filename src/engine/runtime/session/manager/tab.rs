mod archive;
mod directory;
mod shutdown;
mod snapshot;
mod tab_view;
use self::snapshot::TabSnapshot;
use super::BlockingExecutor;
use super::shell_session::ShellSession;
use crate::runtime::protocol::{OutputTokenizer, RequestRejected, ShellView, ViewResult};
use alloc::sync::{Arc, Weak};
use anyhow::Result;
pub(super) use directory::TabDirectory;
use parking_lot::Mutex;
use tokio_util::task::TaskTracker;
pub(super) struct Tab {
    id: String,
    directory: Weak<TabDirectory>,
    operation: Arc<tokio::sync::Mutex<()>>,
    blocking: BlockingExecutor,
    pub(super) tokenizer: Arc<OutputTokenizer>,
    pub(super) supervisors: TaskTracker,
    state: Mutex<TabState>,
}
struct TabState {
    session: Option<Arc<ShellSession>>,
    snapshot: TabSnapshot,
}
impl Tab {
    pub(super) fn new(
        id: String,
        directory: Weak<TabDirectory>,
        session: Arc<ShellSession>,
        blocking: BlockingExecutor,
        tokenizer: Arc<OutputTokenizer>,
        supervisors: TaskTracker,
    ) -> Result<Self> {
        let snapshot = TabSnapshot::from_session(&session)?;
        Ok(Self {
            id,
            directory,
            operation: Arc::default(),
            blocking,
            tokenizer,
            supervisors,
            state: Mutex::new(TabState {
                session: Some(session),
                snapshot,
            }),
        })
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
    pub(super) fn remember(&self, session: &ShellSession) -> Result<TabSnapshot> {
        let snapshot = TabSnapshot::from_session(session)?;
        self.state.lock().snapshot = snapshot.clone();
        Ok(snapshot)
    }
    pub(super) fn record_closure(&self, session: &ShellSession) -> Result<()> {
        let snapshot = TabSnapshot::from_session(session);
        let mut state = self.state.lock();
        state.session = None;
        let final_snapshot = snapshot?;
        state.snapshot = final_snapshot.clone();
        drop(state);
        self.archive_tab(&final_snapshot);
        Ok(())
    }
    pub(super) fn snapshot_view(&self) -> ViewResult {
        self.state.lock().snapshot.clone().into_view(false)
    }
    pub(super) fn snapshot_shell_view(&self) -> ShellView {
        self.state.lock().snapshot.clone().shell_view(false)
    }
    pub(super) fn optional_session(&self) -> Option<Arc<ShellSession>> {
        self.state.lock().session.clone()
    }
    pub(super) fn observe_session<T>(&self, observe: impl FnOnce(&ShellSession) -> T) -> Option<T> {
        self.state.lock().session.as_deref().map(observe)
    }
    pub(super) fn has_session(&self) -> bool {
        self.state.lock().session.is_some()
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
