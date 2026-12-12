use crate::runtime::session::PathWatch;
use anyhow::{Context as _, Result};
use core::time::Duration;
use std::path::Path;
use std::process::{Child, ExitStatus};
pub(super) fn run_shell_until_exit(
    ready_file: &Path,
    spawn: impl FnOnce() -> Result<Child>,
    on_ready: impl FnOnce() -> Result<()>,
) -> Result<ExitStatus> {
    let watch = PathWatch::file(ready_file).context("failed to watch nested shell startup")?;
    let mut child = spawn()?;
    let activation = (|| {
        let events = watch.events();
        let mut status = None;
        loop {
            if events.wait_blocking(Duration::from_millis(25), || {
                status = child.try_wait().context("failed to inspect nested shell")?;
                Ok(status.is_some() || ready_file.try_exists()?)
            })? {
                break;
            }
        }
        drop(watch);
        if status.is_none() {
            on_ready()?;
        }
        Ok(status)
    })();
    match activation {
        Ok(Some(status)) => Ok(status),
        Ok(None) => child.wait().context("failed to wait for nested shell"),
        Err(error) => {
            stop(&mut child);
            Err(error)
        }
    }
}
fn stop(child: &mut Child) {
    let stopped = (|| {
        child.kill()?;
        child.wait()
    })();
    if let Err(error) = stopped {
        tracing::error!("could not stop nested shell after failed activation");
        tracing::debug!(%error, "nested shell shutdown failure");
    }
}
