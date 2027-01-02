use super::ResourceAlertSettings;
use anyhow::{Context as _, Result, ensure};
use core::time::Duration;
use serde::Deserialize;
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct DaemonSettings {
    #[serde(skip)]
    pub(crate) offline: bool,
    pub(crate) service_name: String,
    pub(crate) unix_normal_user: String,
    pub(crate) blocking_concurrency: usize,
    pub(crate) resource_alerts: ResourceAlertSettings,
    shutdown_timeout_seconds: f64,
}
impl DaemonSettings {
    pub(crate) fn shutdown_timeout(&self) -> Result<Duration> {
        Duration::try_from_secs_f64(self.shutdown_timeout_seconds)
            .context("daemon.shutdown_timeout_seconds must be finite and non-negative")
    }
    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            !self.shutdown_timeout()?.is_zero(),
            "Daemon shutdown timeout is zero"
        );
        ensure!(
            self.blocking_concurrency > 0
                && self.blocking_concurrency <= tokio::sync::Semaphore::MAX_PERMITS,
            "daemon.blocking_concurrency is outside the supported semaphore range"
        );
        Ok(())
    }
}
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct IpcSettings {
    setup_timeout_seconds: f64,
    pub(crate) max_frame_bytes: usize,
    #[cfg(windows)]
    pub(crate) windows_access_control: String,
    #[cfg(windows)]
    pub(crate) windows_security_label: String,
}
impl IpcSettings {
    pub(crate) fn setup_timeout(&self) -> Result<Duration> {
        Duration::try_from_secs_f64(self.setup_timeout_seconds)
            .context("ipc.setup_timeout_seconds must be finite and non-negative")
    }
    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            !self.setup_timeout()?.is_zero(),
            "IPC setup timeout is zero"
        );
        ensure!(
            self.max_frame_bytes > 0 && u32::try_from(self.max_frame_bytes).is_ok(),
            "ipc.max_frame_bytes must be in 1..=4294967295"
        );
        Ok(())
    }
}
