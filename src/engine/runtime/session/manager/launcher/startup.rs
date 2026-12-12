use super::ShellSession;
use alloc::sync::Arc;
use anyhow::{Context as _, Result, bail, ensure};
use core::time::Duration;
use std::path::Path;
pub(super) fn wait(session: &mut ShellSession, ready_file: &Path, timeout: Duration) -> Result<()> {
    let events = session.workspace_events();
    let screen = session.terminal();
    let child = session.startup_child();
    super::process_watch::monitor_child(child, events.clone(), Arc::clone(&screen))?;
    let ready = events.wait_blocking(timeout, || {
        if let Some(status) = child
            .try_wait()
            .context("failed to inspect shell startup")?
        {
            bail!(
                "shell exited during startup with status {status}; screen: {}",
                screen.contents().trim()
            );
        }
        let published = ready_file.try_exists()?;
        ensure!(
            !screen.closed_during_startup()?,
            "shell terminal closed during startup; screen: {}",
            screen.contents().trim()
        );
        Ok(published)
    })?;
    ensure!(
        ready,
        "shell did not report startup readiness within {timeout:?}; screen: {}",
        screen.contents().trim()
    );
    Ok(())
}
