use super::{Dispatcher, ServerConnection, response_from};
use crate::foundation::config::Settings;
use crate::runtime::{daemon_lock, protocol::Payload, service_control};
use crate::session::HostedShutdown;
use anyhow::{Context as _, Result};
use core::time::Duration;
use tokio::task::JoinSet;
pub(super) enum Shutdown {
    External(ServerConnection),
    Hosted(HostedShutdown),
}
pub(super) async fn finish(
    reason: Result<Shutdown>,
    mut workers: JoinSet<Result<()>>,
    http: Option<crate::mcp::HttpServer>,
    dispatcher: &Dispatcher,
    instance: daemon_lock::DaemonLock,
    mut settings: Settings,
) -> Result<()> {
    let timeout = settings.daemon.shutdown_timeout()?;
    match reason {
        Ok(Shutdown::Hosted(request)) => {
            let _startup = daemon_lock::acquire_startup(&settings)?;
            if let Some(command) = request.settled
                && tokio::time::timeout(timeout, command.cancelled())
                    .await
                    .is_err()
            {
                tracing::warn!("timed out waiting for the command requesting daemon shutdown");
            }
            cleanup(dispatcher, http, &mut workers, timeout, true).await?;
            drop(instance);
            if let Some(options) = request.restart {
                settings.daemon.offline = options.offline;
                settings.mcp.single_parameter_run = options.single_parameter_run;
                service_control::start_locked(&settings).await?;
            }
            Ok(())
        }
        Ok(Shutdown::External(mut connection)) => {
            let completion = cleanup(dispatcher, http, &mut workers, timeout, false).await;
            let response = response_from(
                completion
                    .as_ref()
                    .map(|&()| Payload::ShutdownComplete)
                    .map_err(|error| {
                        super::Failure::capture(
                            error,
                            crate::runtime::protocol::RuntimeFailure::Request(
                                super::RequestKind::Shutdown,
                            ),
                        )
                    }),
                None,
            );
            let sent = connection.send(response).await;
            completion?;
            sent.context("failed to acknowledge daemon shutdown")
        }
        Err(error) => {
            cleanup(dispatcher, http, &mut workers, timeout, false).await?;
            Err(error)
        }
    }
}
async fn cleanup(
    dispatcher: &Dispatcher,
    http: Option<crate::mcp::HttpServer>,
    workers: &mut JoinSet<Result<()>>,
    timeout: Duration,
    graceful: bool,
) -> Result<()> {
    if !graceful {
        workers.abort_all();
    }
    let (stopped, drained, http_stopped) =
        tokio::join!(dispatcher.shutdown(), drain(workers, timeout), async {
            if let Some(server) = http {
                server.stop(timeout, graceful).await?;
            }
            Ok(())
        });
    stopped.and(drained).and(http_stopped).inspect_err(|error| {
        tracing::error!("daemon shutdown failed");
        tracing::debug!(
            error = format!("{error:#}"),
            "daemon shutdown failure details"
        );
    })
}
async fn drain(workers: &mut JoinSet<Result<()>>, timeout: Duration) -> Result<()> {
    tokio::time::timeout(timeout, async {
        while let Some(result) = workers.join_next().await {
            super::report_worker(result);
        }
    })
    .await
    .context("IPC responses did not finish before shutdown")
}
