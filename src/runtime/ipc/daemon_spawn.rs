use super::process_flags;
use crate::foundation::config::MCP_SINGLE_PARAMETER_RUN_ENV;
use crate::runtime::daemon::report::{
    READY_FILE_ENV, READY_STDOUT_ENV, StartupReply, StartupReporter,
};
use anyhow::{Context as _, Result, bail};
use core::time::Duration;
use std::process::{Command, Stdio};
pub(super) const DAEMON_SUBCOMMAND: &str = "internal-run-daemon";
const LAUNCHER_SUBCOMMAND: &str = "internal-launch-daemon";
#[derive(Clone, Copy)]
pub(super) enum StartupProcess {
    Launcher,
    Daemon,
}
pub(crate) fn spawn_daemon(
    service_name: &str,
    timeout: Duration,
    single_parameter_run: bool,
    offline: bool,
) -> Result<()> {
    let startup_file = startup_file()?;
    let mut launcher =
        spawn_launcher_process(service_name, &startup_file, single_parameter_run, offline)
            .context("failed to spawn daemon launcher")?;
    let reported = wait_for_startup_file(&startup_file, &mut launcher, timeout);
    match (reported, remove_startup_file(&startup_file)) {
        (Ok(()), removed) => removed,
        (Err(error), Ok(())) => Err(error),
        (Err(error), Err(cleanup)) => Err(error.context(format!("{cleanup:#}"))),
    }
}
fn remove_startup_file(path: &std::path::Path) -> Result<()> {
    match fs_err::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context("failed to remove daemon startup report"),
    }
}
pub(crate) fn run_launcher(service_name: &str) -> Result<()> {
    let mut startup_reporter = StartupReporter::from_env();
    match spawn_daemon_child(service_name) {
        Ok(()) => Ok(()),
        Err(error) => {
            startup_reporter.failed(&error);
            Err(error)
        }
    }
}
fn spawn_daemon_child(service_name: &str) -> Result<()> {
    #[cfg(windows)]
    if process_flags::needs_shell_parent_daemon_spawn() {
        return process_flags::spawn_with_shell_parent(service_name);
    }
    let _daemon = spawn_daemon_process(service_name).context("failed to spawn detached daemon")?;
    Ok(())
}
fn startup_file() -> Result<std::path::PathBuf> {
    Ok(crate::foundation::workspace::daemon_root()?
        .join("daemon-startup")
        .join(format!("{}-{}.json", std::process::id(), nanoid::nanoid!())))
}
fn spawn_launcher_process(
    service_name: &str,
    startup_file: &std::path::Path,
    single_parameter_run: bool,
    offline: bool,
) -> Result<std::process::Child> {
    let mut command = startup_command(LAUNCHER_SUBCOMMAND)?;
    command
        .env("FUNCTERM_DAEMON_SERVICE_NAME", service_name)
        .env(
            MCP_SINGLE_PARAMETER_RUN_ENV,
            single_parameter_run.to_string(),
        )
        .env(crate::foundation::config::OFFLINE_ENV, offline.to_string())
        .env(READY_FILE_ENV, startup_file)
        .stdout(Stdio::null());
    process_flags::spawn_detached(command, StartupProcess::Launcher)
        .with_context(|| format!("failed to spawn {LAUNCHER_SUBCOMMAND}"))
}
fn spawn_daemon_process(service_name: &str) -> Result<std::process::Child> {
    let mut command = startup_command(DAEMON_SUBCOMMAND)?;
    command
        .env("FUNCTERM_DAEMON_SERVICE_NAME", service_name)
        .stdout(Stdio::null());
    process_flags::spawn_detached(command, StartupProcess::Daemon)
        .with_context(|| format!("failed to spawn {DAEMON_SUBCOMMAND}"))
}
fn startup_command(subcommand: &str) -> Result<Command> {
    let current_exe = std::env::current_exe().context("failed to locate current executable")?;
    let mut command = Command::new(current_exe);
    command
        .arg(subcommand)
        .env_remove(READY_STDOUT_ENV)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    Ok(command)
}
fn wait_for_startup_file(
    path: &std::path::Path,
    launcher: &mut std::process::Child,
    timeout: Duration,
) -> Result<()> {
    if wait_for_path(path, timeout)? {
        return read_startup_file(path);
    }
    if let Some(status) = launcher
        .try_wait()
        .context("failed to poll daemon launcher startup status")?
    {
        bail!("daemon launcher exited before startup report with status {status}");
    }
    bail!("daemon startup report was not published within {timeout:?}");
}
fn read_startup_file(path: &std::path::Path) -> Result<()> {
    let text = fs_err::read_to_string(path)?;
    match sonic_rs::from_str::<StartupReply>(text.trim_end())
        .context("failed to parse daemon startup report")?
    {
        StartupReply::Ready { http_address: _ } => Ok(()),
        StartupReply::AlreadyRunning { service_name } => {
            Err(crate::runtime::daemon_lock::DaemonAlreadyRunning(service_name).into())
        }
        StartupReply::Failed { message } => bail!(message),
    }
}
fn wait_for_path(path: &std::path::Path, limit: Duration) -> Result<bool> {
    use notify::{RecursiveMode, Watcher as _};
    use std::sync::mpsc::{RecvTimeoutError, channel};
    if path.try_exists()? {
        return Ok(true);
    }
    if limit.is_zero() {
        return Ok(false);
    }
    let parent = path.parent().context("startup report has no parent")?;
    fs_err::create_dir_all(parent)?;
    let (sender, changes) = channel();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if sender.send(event).is_err() {
            tracing::debug!("startup report watch ended");
        }
    })?;
    watcher.watch(parent, RecursiveMode::NonRecursive)?;
    let started = std::time::Instant::now();
    while !path.try_exists()? {
        let Some(remaining) = limit.checked_sub(started.elapsed()) else {
            return Ok(false);
        };
        match crate::runtime::protocol::time_consumption::exclude(|| {
            changes.recv_timeout(remaining)
        })? {
            Ok(event) => {
                event.context("startup report watch failed")?;
            }
            Err(RecvTimeoutError::Timeout) => return Ok(path.try_exists()?),
            Err(RecvTimeoutError::Disconnected) => bail!("startup report watch disconnected"),
        }
    }
    Ok(true)
}
