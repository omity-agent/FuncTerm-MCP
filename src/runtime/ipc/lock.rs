use crate::foundation::config::Settings;
use anyhow::{Context as _, Result};
use named_lock::{NamedLock, NamedLockGuard};
#[derive(Debug, thiserror::Error)]
#[error("daemon is already running for IPC service {0}")]
pub(crate) struct DaemonAlreadyRunning(pub(crate) String);
pub(crate) struct DaemonLock {
    _lock: NamedLock,
    _guard: NamedLockGuard,
}
pub(crate) fn acquire_instance(settings: &Settings) -> Result<DaemonLock> {
    let lock = create_lock(settings, "instance")?;
    match lock.try_lock() {
        Ok(guard) => Ok(DaemonLock {
            _lock: lock,
            _guard: guard,
        }),
        Err(named_lock::Error::WouldBlock) => {
            Err(DaemonAlreadyRunning(settings.daemon.service_name.clone()).into())
        }
        Err(error) => Err(error).context("failed to acquire daemon instance lock"),
    }
}
pub(crate) fn already_running_service_name(error: &anyhow::Error) -> Option<&str> {
    error.chain().find_map(|source| {
        source
            .downcast_ref::<DaemonAlreadyRunning>()
            .map(|failure| failure.0.as_str())
    })
}
pub(crate) fn acquire_startup(settings: &Settings) -> Result<DaemonLock> {
    let lock = create_lock(settings, "startup")?;
    let guard = lock
        .lock()
        .context("failed to acquire daemon startup lock")?;
    Ok(DaemonLock {
        _lock: lock,
        _guard: guard,
    })
}
pub(super) fn wait_for_exit(settings: &Settings) -> Result<()> {
    let lock = create_lock(settings, "instance")?;
    let _guard = lock
        .lock()
        .context("failed to wait for daemon instance shutdown")?;
    Ok(())
}
fn create_lock(settings: &Settings, kind: &str) -> Result<NamedLock> {
    let name = super::transport::lock_name(&settings.daemon.service_name, kind);
    #[cfg(windows)]
    let _secured = super::object_security::create_mutex(&name, &settings.ipc)
        .with_context(|| format!("failed to create daemon {kind} lock"))?;
    NamedLock::create(&name).with_context(|| format!("failed to create daemon {kind} lock"))
}
