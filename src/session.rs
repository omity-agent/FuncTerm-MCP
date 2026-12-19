mod command;
mod control;
mod pty;
mod tab;
use crate::foundation::config::Settings;
use crate::runtime::protocol::{
    OutputTokenizer, RequestRejected, TabSpec, ViewResult, time_consumption,
};
use alloc::sync::Arc;
use anyhow::{Context as _, Result, ensure};
pub(crate) use control::{Host, HostedShutdown};
use core::num::NonZeroUsize;
use core::time::Duration;
use std::path::Path;
use tokio::sync::OwnedSemaphorePermit;
use tokio::sync::Semaphore;
use tokio_util::task::TaskTracker;
pub(crate) struct Manager {
    launcher: pty::ShellLauncher,
    pub(crate) tabs: Arc<tab::TabDirectory>,
    blocking: BlockingExecutor,
    tokenizer: Arc<OutputTokenizer>,
    startups: TaskTracker,
    launch_slots: Arc<Semaphore>,
    supervisors: TaskTracker,
    shutdown_timeout: core::time::Duration,
}
impl Manager {
    pub(crate) fn new(settings: Settings, host: Arc<crate::session::Host>) -> Result<Self> {
        let blocking = BlockingExecutor::new(settings.daemon.blocking_concurrency);
        let tokenizer = Arc::new(OutputTokenizer::new(&settings.output.token_encoding)?);
        let shutdown_timeout = settings.daemon.shutdown_timeout()?;
        let launch_slots = Arc::new(Semaphore::new(settings.daemon.blocking_concurrency));
        Ok(Self {
            launcher: pty::ShellLauncher::new(settings, host)?,
            tabs: Arc::new(tab::TabDirectory::new(blocking.clone())?),
            blocking,
            tokenizer,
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
        self.launcher.cancel_startup();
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
    pub(crate) async fn new_tab(self: &Arc<Self>, spec: TabSpec) -> Result<String> {
        let slot = Arc::clone(&self.launch_slots)
            .acquire_owned()
            .await
            .context("daemon is shutting down")?;
        let manager = Arc::clone(self);
        self.startups
            .spawn(time_consumption::inherit(async move {
                let _slot = slot;
                manager.launch_tab(spec).await
            }))
            .await
            .context("Tab startup task failed")?
    }
    async fn launch_tab(self: &Arc<Self>, spec: TabSpec) -> Result<String> {
        let manager = Arc::clone(self);
        let (tab_id, pending) = time_consumption::blocking(move || {
            ensure!(!manager.startups.is_closed(), "daemon is shutting down");
            validate_directory(&spec.starting_directory)?;
            let id = manager.tabs.next_tab_id();
            let startup = manager.launcher.launch(&id, spec)?;
            Ok((id, startup))
        })
        .await?;
        let session = pending.ready().await?;
        let terminal = session.terminal();
        let tab = Arc::new(tab::Tab::new(
            tab_id.clone(),
            Arc::downgrade(&self.tabs),
            session,
            self.blocking.clone(),
            Arc::clone(&self.tokenizer),
            self.supervisors.clone(),
        ));
        self.tabs.insert(Arc::clone(&tab));
        tab.supervise_lifetime(terminal);
        Ok(tab_id)
    }
}
fn validate_directory(starting_directory: &Path) -> Result<()> {
    match starting_directory.metadata() {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => return Err(invalid_directory(starting_directory).into()),
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound
                    | std::io::ErrorKind::NotADirectory
                    | std::io::ErrorKind::InvalidInput
            ) =>
        {
            return Err(invalid_directory(starting_directory).into());
        }
        Err(error) => return Err(error).context("failed to inspect starting_directory"),
    }
    Ok(())
}
fn invalid_directory(path: &Path) -> RequestRejected {
    RequestRejected::new(format!(
        "starting_directory does not exist or is not a directory: {}",
        path.display()
    ))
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
