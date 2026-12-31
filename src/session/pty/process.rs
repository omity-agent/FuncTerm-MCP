use anyhow::{Context as _, Result};
#[cfg(unix)]
use kill_tree::{Config, blocking::kill_tree_with_config};
use parking_lot::Mutex;
use portable_pty::{Child, ChildKiller};
use std::thread::JoinHandle;
type ShellChild = Box<dyn Child + Send + Sync>;
pub(super) fn guard(
    child: ShellChild,
) -> scopeguard::ScopeGuard<ShellChild, impl FnOnce(ShellChild)> {
    scopeguard::guard(child, |mut shell| {
        cleanup(shell.as_mut(), "unregistered shell child");
    })
}
pub(in crate::session) struct ProcessTree {
    #[cfg(unix)]
    process_id: Mutex<Option<rustix::process::Pid>>,
    #[cfg(windows)]
    job: Mutex<Option<super::containment::ProcessGuard>>,
}
impl ProcessTree {
    pub(super) fn attach(
        child: &dyn Child,
        tree_killer: Option<Box<dyn ChildKiller + Send + Sync>>,
    ) -> Result<Self> {
        #[cfg(windows)]
        let job = super::containment::assign(child, tree_killer)?;
        #[cfg(unix)]
        {
            anyhow::ensure!(
                tree_killer.is_none(),
                "an external process guard is not supported for Unix PTYs"
            );
            let process_id = super::process_watch::observe_process(child)?;
            Ok(Self {
                process_id: Mutex::new(Some(process_id)),
            })
        }
        #[cfg(windows)]
        Ok(Self {
            job: Mutex::new(Some(job)),
        })
    }
    #[cfg(windows)]
    pub(super) fn terminate(&self) -> Result<()> {
        let mut stored_job = self.job.lock();
        if let Some(job) = stored_job.as_mut() {
            job.terminate()
                .context("failed to terminate shell containment Job")?;
            *stored_job = None;
        }
        drop(stored_job);
        Ok(())
    }
    #[cfg(unix)]
    pub(super) fn terminate(&self) -> Result<()> {
        use rustix::io::Errno;
        use rustix::process::{Signal, kill_process_group};
        let mut stored_process_id = self.process_id.lock();
        let Some(group) = *stored_process_id else {
            return Ok(());
        };
        let process_id = u32::try_from(group.as_raw_pid())?;
        let config = Config {
            include_target: false,
            signal: "SIGKILL".to_owned(),
        };
        tracing::debug!(process_id, "terminating shell process tree");
        kill_tree_with_config(process_id, &config)
            .with_context(|| format!("failed to terminate shell process tree {process_id}"))?;
        match kill_process_group(group, Signal::KILL) {
            Ok(()) | Err(Errno::SRCH) => {}
            #[cfg(target_os = "macos")]
            Err(Errno::PERM) if super::process_watch::poll_exit(group)?.is_some() => {}
            Err(error) => return Err(error).context("failed to terminate shell process group"),
        }
        tracing::debug!(process_id, "shell process tree termination requested");
        *stored_process_id = None;
        drop(stored_process_id);
        Ok(())
    }
}
impl Drop for ProcessTree {
    fn drop(&mut self) {
        if let Err(error) = self.terminate() {
            tracing::error!(%error, "failed to terminate abandoned shell process tree");
        }
    }
}
pub(super) fn cleanup(child: &mut (dyn Child + Send + Sync), description: &str) {
    match child.try_wait() {
        Ok(Some(_)) => {}
        Ok(None) => {
            if let Err(error) = child.kill() {
                tracing::error!(%error, description, "failed to terminate process");
            }
            if let Err(error) = child.wait() {
                tracing::error!(%error, description, "failed to wait for process");
            }
        }
        Err(error) => tracing::error!(%error, description, "failed to poll process"),
    }
}
pub(super) fn join_reader(reader: JoinHandle<()>, description: &str) {
    if reader.join().is_err() {
        tracing::error!(description, "thread panicked during shell cleanup");
    }
}
