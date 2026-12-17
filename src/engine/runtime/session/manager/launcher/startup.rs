use super::ShellSession;
use alloc::sync::Arc;
use anyhow::{Context as _, Result, bail, ensure};
use core::time::Duration;
pub(super) fn wait(
    session: &mut ShellSession,
    timeout: Duration,
    stopping: &tokio_util::sync::CancellationToken,
) -> Result<()> {
    let hub = session.hub();
    let events = &hub.changed;
    let screen = session.terminal();
    let child = session.startup_child();
    super::process_watch::monitor_child(child, Arc::clone(events), Arc::clone(&screen))?;
    let waiting = crate::runtime::session::observation::wait_until(events, timeout, || {
        if let Some(status) = child
            .try_wait()
            .context("failed to inspect shell startup")?
        {
            bail!(
                "shell exited during startup with status {status}; screen: {}",
                screen.contents().text.trim()
            );
        }
        let published = hub.ready();
        ensure!(
            !screen.closed_during_startup()?,
            "shell terminal closed during startup; screen: {}",
            screen.contents().text.trim()
        );
        Ok(published)
    });
    let ready = crate::runtime::protocol::time_consumption::exclude(|| {
        tokio::runtime::Handle::current().block_on(async {
            tokio::select! {
                biased;
                () = stopping.cancelled() => bail!("daemon is shutting down"),
                result = waiting => result,
            }
        })
    })??;
    ensure!(
        ready,
        "shell did not report startup readiness within {timeout:?}; screen: {}",
        screen.contents().text.trim()
    );
    Ok(())
}
