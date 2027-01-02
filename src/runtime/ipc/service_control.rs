use super::{client, daemon_spawn, lock};
use crate::foundation::config::Settings;
use crate::runtime::bridge::{self, DaemonReply, Restart};
use crate::runtime::protocol::Request;
use anyhow::{Context as _, Result, bail};
#[derive(Clone, Copy)]
pub(crate) enum Operation {
    Start,
    Stop { force: bool },
    Restart { force: bool },
}
pub(crate) async fn execute(settings: &Settings, operation: Operation) -> Result<&'static str> {
    let configuration = settings.clone();
    tokio::task::spawn_blocking(move || {
        if let Some(reply) = control_host(&configuration, operation)? {
            return Ok(reply);
        }
        let _lifecycle_lock = lock::acquire_startup(&configuration)?;
        tokio::runtime::Handle::current().block_on(execute_locked(&configuration, operation))
    })
    .await
    .context("daemon lifecycle worker failed")?
}
fn control_host(settings: &Settings, operation: Operation) -> Result<Option<&'static str>> {
    if std::env::var_os(crate::shell::shims::HOST_SERVICE_ENV).as_deref()
        != Some(std::ffi::OsStr::new(&settings.daemon.service_name))
    {
        return Ok(None);
    }
    let (force, restart) = match operation {
        Operation::Start => return Ok(None),
        Operation::Stop { force } => (force, None),
        Operation::Restart { force } => (
            force,
            Some(Restart {
                offline: settings.daemon.offline,
                single_parameter_run: settings.mcp.single_parameter_run,
            }),
        ),
    };
    let response = bridge::query(&bridge::Request::Daemon(bridge::DaemonRequest {
        command: bridge::active_command_id()?,
        service_name: settings.daemon.service_name.clone(),
        force,
        restart,
    }))
    .context("cannot contact the daemon hosting this Tab")?;
    match response {
        DaemonReply::OtherService => Ok(None),
        DaemonReply::ForceRequired => {
            bail!("Cannot stop or restart the daemon hosting this Tab without --force")
        }
        DaemonReply::InactiveCommand => {
            bail!("Only the active command can stop or restart the daemon hosting this Tab")
        }
        DaemonReply::Busy => bail!("Daemon shutdown is already in progress"),
        DaemonReply::Accepted => Ok(Some(if restart.is_some() {
            "daemon restart requested"
        } else {
            "daemon stop requested"
        })),
    }
}
async fn execute_locked(settings: &Settings, operation: Operation) -> Result<&'static str> {
    match operation {
        Operation::Start => Ok(if start_locked(settings).await? {
            "daemon started"
        } else {
            "daemon is already running"
        }),
        Operation::Stop { force: _ } => Ok(if stop_locked(settings).await? {
            "daemon stopped"
        } else {
            "daemon is not running"
        }),
        Operation::Restart { force: _ } => {
            stop_locked(settings).await?;
            start_locked(settings).await?;
            Ok("daemon restarted")
        }
    }
}
async fn stop_locked(settings: &Settings) -> Result<bool> {
    let Some(mut connection) = client::DaemonClient::connect_if_running(settings).await? else {
        return Ok(false);
    };
    tokio::time::timeout(
        settings.daemon.shutdown_timeout()?,
        connection.call(Request::Shutdown),
    )
    .await
    .context("daemon did not shut down before the IPC shutdown timeout")??;
    lock::wait_for_exit(settings)?;
    Ok(true)
}
pub(crate) async fn start_locked(settings: &Settings) -> Result<bool> {
    if client::probe(settings).await?.is_some() {
        return Ok(false);
    }
    let service_name = settings.daemon.service_name.clone();
    let timeout = settings.ipc.setup_timeout()?;
    let offline = settings.daemon.offline;
    let single_parameter_run = settings.mcp.single_parameter_run;
    let spawned = tokio::task::spawn_blocking(move || {
        daemon_spawn::spawn_daemon(&service_name, timeout, single_parameter_run, offline)
    })
    .await
    .context("daemon launch worker failed")?;
    if let Err(error) = spawned
        && lock::already_running_service_name(&error).is_none()
    {
        return Err(error);
    }
    if client::probe(settings).await?.is_some() {
        return Ok(true);
    }
    bail!("daemon startup completed without accepting IPC connections")
}
