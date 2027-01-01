mod command;
mod control;
mod pty;
mod tab;
use crate::foundation::config::Settings;
use crate::runtime::protocol::{OutputTokenizer, TabSpec, ViewResult, time_consumption};
use alloc::sync::Arc;
use anyhow::{Context as _, Result, ensure};
pub(crate) use control::{Host, HostedShutdown};
use core::num::NonZeroUsize;
use core::time::Duration;
use tokio::sync::OwnedSemaphorePermit;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
pub(crate) struct Manager {
    launcher: pty::ShellLauncher,
    pub(crate) tabs: Arc<tab::TabDirectory>,
    blocking: BlockingExecutor,
    tokenizer: Arc<OutputTokenizer>,
    stopping: CancellationToken,
    startups: TaskTracker,
    launch_slots: Semaphore,
    supervisors: TaskTracker,
    shutdown_timeout: core::time::Duration,
}
impl Manager {
    pub(crate) fn new(settings: Settings, host: Arc<crate::session::Host>) -> Result<Self> {
        let blocking = BlockingExecutor::new(settings.daemon.blocking_concurrency);
        let tokenizer = Arc::new(OutputTokenizer::new(&settings.output.token_encoding)?);
        let shutdown_timeout = settings.daemon.shutdown_timeout()?;
        let launch_slots = Semaphore::new(settings.daemon.blocking_concurrency);
        Ok(Self {
            launcher: pty::ShellLauncher::new(settings, host)?,
            tabs: Arc::new(tab::TabDirectory::new(blocking.clone())?),
            blocking,
            tokenizer,
            stopping: CancellationToken::new(),
            startups: TaskTracker::new(),
            launch_slots,
            supervisors: TaskTracker::new(),
            shutdown_timeout,
        })
    }
    pub(crate) async fn shutdown(self: &Arc<Self>) -> Result<()> {
        tracing::debug!("waiting for in-flight tab creation before shutdown");
        self.launch_slots.close();
        self.startups.close();
        self.stopping.cancel();
        self.startups.wait().await;
        tracing::debug!("closing daemon tabs");
        let closed = self.tabs.close_all().await;
        self.supervisors.close();
        tracing::debug!("waiting for command supervision during shutdown");
        tokio::time::timeout(self.shutdown_timeout, self.supervisors.wait())
            .await
            .context("command supervision did not finish before daemon shutdown timeout")?;
        closed?;
        let shutting_down = Arc::clone(self);
        self.blocking
            .run(move |_permit| shutting_down.launcher.cleanup())
            .await?;
        tracing::debug!("daemon terminal session shutdown completed");
        Ok(())
    }
    pub(crate) async fn view(
        &self,
        id: &str,
        wait_timeout: Duration,
        start_token: NonZeroUsize,
    ) -> Result<ViewResult> {
        let view = self.tabs.view(id, wait_timeout).await?;
        if start_token == NonZeroUsize::MIN {
            return Ok(view);
        }
        let tokenizer = Arc::clone(&self.tokenizer);
        self.blocking
            .run(move |_permit| tokenizer.start_at(view, start_token))
            .await
    }
    pub(crate) fn new_tab(self: &Arc<Self>, spec: TabSpec) -> Result<String> {
        ensure!(!self.startups.is_closed(), "daemon is shutting down");
        let stopping = self.stopping.child_token();
        let (id, registration) = self.tabs.reserve(stopping.clone());
        let tab_id = id.clone();
        let manager = Arc::clone(self);
        self.startups.spawn(async move {
            let result = manager.launch_tab(&tab_id, spec, &stopping).await;
            registration.complete(&tab_id, result, stopping.is_cancelled());
        });
        Ok(id)
    }
    async fn launch_tab(
        self: &Arc<Self>,
        id: &str,
        spec: TabSpec,
        stopping: &CancellationToken,
    ) -> Result<Arc<tab::Tab>> {
        let _slot = tokio::select! {
            biased;
            () = stopping.cancelled() => anyhow::bail!("Tab startup cancelled"),
            slot = self.launch_slots.acquire() => slot.context("daemon is shutting down")?,
        };
        let manager = Arc::clone(self);
        let tab_id = id.to_owned();
        let cancelled = stopping.clone();
        let pending = time_consumption::blocking(move || {
            ensure!(!cancelled.is_cancelled(), "Tab startup cancelled");
            manager.launcher.launch(&tab_id, spec)
        })
        .await?;
        let session = pending.ready(stopping).await?;
        let terminal = session.terminal();
        let tab = Arc::new(tab::Tab::new(
            id.to_owned(),
            Arc::downgrade(&self.tabs),
            session,
            self.blocking.clone(),
            Arc::clone(&self.tokenizer),
            self.supervisors.clone(),
        ));
        tab.supervise_lifetime(terminal);
        Ok(tab)
    }
}
#[derive(Clone)]
struct BlockingExecutor {
    permits: Arc<Semaphore>,
}
impl BlockingExecutor {
    fn new(concurrency: usize) -> Self {
        Self {
            permits: Arc::new(Semaphore::new(concurrency)),
        }
    }
    async fn run<T, F>(&self, operation: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(OwnedSemaphorePermit) -> Result<T> + Send + 'static,
    {
        let permit = Arc::clone(&self.permits)
            .acquire_owned()
            .await
            .context("blocking executor is closed")?;
        time_consumption::blocking(move || operation(permit)).await
    }
}
