mod command;
mod executor;
mod launcher;
mod shell_session;
mod tab;
use crate::foundation::config::Settings;
use crate::runtime::protocol::{EnvironmentSnapshot, OutputTokenizer, RequestRejected};
use crate::shell::ShellChoice;
use alloc::sync::Arc;
use anyhow::{Context as _, Result, ensure};
use executor::BlockingExecutor;
use shell_session::process;
use std::path::{Path, PathBuf};
use tokio::sync::Semaphore;
use tokio_util::task::TaskTracker;
pub(crate) struct Manager {
    launcher: launcher::ShellLauncher,
    tabs: Arc<tab::TabDirectory>,
    blocking: BlockingExecutor,
    tokenizer: Arc<OutputTokenizer>,
    startups: TaskTracker,
    launch_slots: Arc<Semaphore>,
    supervisors: TaskTracker,
    shutdown_timeout: core::time::Duration,
}
impl Manager {
    pub(crate) async fn close(&self, tab_id: &str) -> Result<()> {
        self.tabs.close(tab_id).await
    }
    pub(crate) fn new(
        settings: Settings,
        host: Arc<crate::runtime::session::Host>,
    ) -> Result<Self> {
        let blocking = BlockingExecutor::new(settings.daemon.blocking_concurrency);
        let tokenizer = Arc::new(OutputTokenizer::new(&settings.output.token_encoding)?);
        let shutdown_timeout = settings.daemon.shutdown_timeout()?;
        let launch_slots = Arc::new(Semaphore::new(settings.daemon.blocking_concurrency));
        Ok(Self {
            launcher: launcher::ShellLauncher::new(settings, host)?,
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
    pub(crate) async fn new_tab(
        self: &Arc<Self>,
        starting_directory: PathBuf,
        starting_shell: ShellChoice,
        load_profile: bool,
        elevated: bool,
        environment: EnvironmentSnapshot,
    ) -> Result<String> {
        let slot = Arc::clone(&self.launch_slots)
            .acquire_owned()
            .await
            .context("daemon is shutting down")?;
        let manager = Arc::clone(self);
        self.blocking
            .run(move |permit| {
                let _slot = slot;
                let _launch = manager.startups.token();
                ensure!(!manager.startups.is_closed(), "daemon is shutting down");
                manager.launch_tab(
                    permit,
                    &starting_directory,
                    starting_shell,
                    load_profile,
                    elevated,
                    environment,
                )
            })
            .await
    }
    fn launch_tab(
        &self,
        permit: tokio::sync::OwnedSemaphorePermit,
        starting_directory: &Path,
        starting_shell: ShellChoice,
        load_profile: bool,
        elevated: bool,
        environment: EnvironmentSnapshot,
    ) -> Result<String> {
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
        let tab_id = self.tabs.next_tab_id();
        let session = self.launcher.launch(
            permit,
            &tab_id,
            starting_directory,
            starting_shell,
            load_profile,
            elevated,
            environment,
        )?;
        let terminal = session.terminal();
        let tab = Arc::new(tab::Tab::new(
            tab_id.clone(),
            Arc::downgrade(&self.tabs),
            session,
            self.blocking.clone(),
            Arc::clone(&self.tokenizer),
            self.supervisors.clone(),
        )?);
        self.tabs.insert(Arc::clone(&tab));
        tab.supervise_lifetime(terminal);
        Ok(tab_id)
    }
}
fn invalid_directory(path: &Path) -> RequestRejected {
    RequestRejected::new(format!(
        "starting_directory does not exist or is not a directory: {}",
        path.display()
    ))
}
