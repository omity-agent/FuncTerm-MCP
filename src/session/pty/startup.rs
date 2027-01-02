use super::ShellSession;
use crate::runtime::protocol::RuntimeFailure;
use crate::runtime::{protocol::time_consumption, wait_until};
use alloc::sync::Arc;
use anyhow::{Context as _, Result, bail, ensure};
use core::time::Duration;
use portable_pty::MasterPty;
use std::path::PathBuf;
use std::time::Instant;
use tokio_util::sync::CancellationToken;
pub(in crate::session) struct PendingShell {
    pub(super) master: Option<Box<dyn MasterPty + Send>>,
    pub(super) session: ShellSession,
    pub(super) exited: CancellationToken,
    pub(super) executable: String,
    pub(super) shell: crate::shell::ShellChoice,
    pub(super) shim_dir: PathBuf,
    pub(super) launch: Instant,
    pub(super) prepared: Duration,
    pub(super) resolved: Duration,
    pub(super) created: Duration,
}
impl PendingShell {
    pub(in crate::session) async fn ready(
        self,
        stopping: &CancellationToken,
    ) -> Result<Arc<ShellSession>> {
        let hub = self.session.hub();
        let timeout = self.session.command_start_timeout;
        let published = tokio::select! {
            biased;
            () = stopping.cancelled() => Ok(false),
            () = self.exited.cancelled() => Ok(false),
            result = wait_until(&hub.changed, timeout, || Ok(hub.ready())) => result,
        };
        let cancelled = stopping.clone();
        time_consumption::blocking(move || self.finish(published, &cancelled)).await
    }
    fn finish(
        self,
        published: Result<bool>,
        stopping: &CancellationToken,
    ) -> Result<Arc<ShellSession>> {
        ensure!(!stopping.is_cancelled(), "Tab startup cancelled");
        self.verify(published?)
            .with_context(|| format!("failed to initialize {} at {}", self.shell.display_name(), self.executable))
            .inspect_err(|_error| tracing::debug!(shim_dir = %self.shim_dir.display(), "shell initialization failed"))?;
        tracing::debug!(
            "FTLAUNCH {} {} {} {} {}",
            self.shell.display_name(),
            self.prepared.as_micros(),
            self.resolved
                .checked_sub(self.prepared)
                .unwrap()
                .as_micros(),
            self.created.checked_sub(self.resolved).unwrap().as_micros(),
            self.launch
                .elapsed()
                .checked_sub(self.created)
                .unwrap()
                .as_micros()
        );
        drop(self.master);
        Ok(Arc::new(self.session))
    }
    fn verify(&self, published: bool) -> Result<()> {
        let screen = &self.session.screen;
        if let Some(status) = self.session.exit_code()? {
            bail!(RuntimeFailure::Exited(self.shell, status));
        }
        ensure!(
            !screen.closed_during_startup()?,
            RuntimeFailure::Closed(self.shell)
        );
        ensure!(
            published,
            RuntimeFailure::Readiness(self.shell, self.session.command_start_timeout)
        );
        Ok(())
    }
}
