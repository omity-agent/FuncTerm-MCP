use super::ShellSession;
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
    pub(super) stopping: CancellationToken,
    pub(super) executable: String,
    pub(super) shell: &'static str,
    pub(super) shim_dir: PathBuf,
    pub(super) launch: Instant,
    pub(super) prepared: Duration,
    pub(super) resolved: Duration,
    pub(super) created: Duration,
}
impl PendingShell {
    pub(in crate::session) async fn ready(self) -> Result<Arc<ShellSession>> {
        let hub = self.session.hub();
        let timeout = self.session.command_start_timeout;
        let published = tokio::select! {
            biased;
            () = self.stopping.cancelled() => Ok(false),
            () = self.exited.cancelled() => Ok(false),
            result = wait_until(&hub.changed, timeout, || Ok(hub.ready())) => result,
        };
        time_consumption::blocking(move || self.finish(published)).await
    }
    fn finish(mut self, published: Result<bool>) -> Result<Arc<ShellSession>> {
        self.verify(published?)
            .with_context(|| format!("failed to initialize {} at {}", self.shell, self.executable))
            .inspect_err(|_error| tracing::debug!(shim_dir = %self.shim_dir.display(), "shell initialization failed"))?;
        tracing::debug!(
            "FTLAUNCH {} {} {} {} {}",
            self.shell,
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
    fn verify(&mut self, published: bool) -> Result<()> {
        ensure!(!self.stopping.is_cancelled(), "daemon is shutting down");
        let screen = &self.session.screen;
        if let Some(status) = self
            .session
            .child
            .get_mut()
            .try_wait()
            .context("failed to inspect shell startup")?
        {
            bail!(
                "shell exited during startup with status {status}; screen: {}",
                screen.contents().text.trim()
            );
        }
        ensure!(
            !screen.closed_during_startup()?,
            "shell terminal closed during startup; screen: {}",
            screen.contents().text.trim()
        );
        ensure!(
            published,
            "shell did not report startup readiness within {:?}; screen: {}",
            self.session.command_start_timeout,
            screen.contents().text.trim()
        );
        Ok(())
    }
}
