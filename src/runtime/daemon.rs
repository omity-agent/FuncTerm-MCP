use crate::foundation::config::Settings;
use crate::runtime::daemon::dispatch::Dispatcher;
use crate::runtime::daemon::report::StartupReporter;
use crate::runtime::protocol::time_consumption::{self, ProcessingTime};
use crate::runtime::protocol::{Payload, Request, RequestKind, RequestRejected, Response};
use crate::runtime::transport::ServerConnection;
use alloc::sync::Arc;
use anyhow::{Context as _, Result};
use interprocess::local_socket::tokio::prelude::*;
use std::io;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
pub(crate) mod dispatch;
pub(crate) mod lan;
pub(crate) mod report;
pub(crate) mod resource_alerts;
mod termination;
pub(crate) async fn run(settings: Settings) -> Result<()> {
    crate::init_diagnostics(&settings.diagnostics.filter)?;
    let mut startup_reporter = StartupReporter::from_env();
    match run_inner(settings, &mut startup_reporter).await {
        Ok(()) => Ok(()),
        Err(error) => {
            startup_reporter.failed(&error);
            Err(error)
        }
    }
}
async fn run_inner(settings: Settings, startup_reporter: &mut StartupReporter) -> Result<()> {
    #[cfg(windows)]
    unsafe { windows::Win32::System::Console::SetConsoleCtrlHandler(None, false) }
        .context("failed to restore Ctrl+C processing for daemon descendants")?;
    let service_name = settings.daemon.service_name.clone();
    let instance = crate::runtime::daemon_lock::acquire_instance(&settings)?;
    let ipc = settings.ipc.clone();
    let configuration = settings.clone();
    let measure_processing = settings.diagnostics.processing_timing;
    let http_listener =
        lan::LocalListener::bind(&settings).context("failed to bind MCP HTTP listener")?;
    let http_address = http_listener.as_ref().map(|socket| socket.address);
    let (requests, mut hosted) = mpsc::channel(1);
    let host = Arc::new(crate::session::Host {
        service_name: service_name.clone(),
        requests,
    });
    let handler =
        tokio::task::spawn_blocking(move || Dispatcher::new(settings, host, http_address))
            .await
            .context("daemon initialization worker failed")??;
    let dispatcher = Arc::new(handler);
    let listener = crate::runtime::transport::listener(&service_name, &ipc)?;
    let mut http = http_listener
        .map(|socket| {
            crate::mcp::HttpServer::serve(socket, configuration.clone(), Arc::clone(&dispatcher))
        })
        .transpose()?;
    startup_reporter.ready(http_address)?;
    let mut workers = JoinSet::new();
    let (shutdown, mut shutdown_requests) = mpsc::channel(1);
    let shutdown_reason = loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok(stream) => {
                    let connection = ServerConnection::new(stream, &ipc);
                    workers.spawn(serve_connection(
                        Arc::clone(&dispatcher),
                        connection,
                        shutdown.clone(),
                        measure_processing,
                    ));
                }
                Err(error) if recoverable_accept_error(&error) => {
                    tracing::warn!(%error, "recoverable IPC accept error");
                }
                Err(error) => break Err(error).context("failed to accept IPC request"),
            },
            Some(connection) = shutdown_requests.recv() => break Ok(termination::Shutdown::External(connection)),
            Some(request) = hosted.recv() => break Ok(termination::Shutdown::Hosted(request)),
            error = async {
                match http.as_mut() {
                    Some(server) => server.failure().await,
                    None => core::future::pending().await,
                }
            } => break Err(error),
            Some(result) = workers.join_next(), if !workers.is_empty() => {
                report_worker(result);
            }
        }
    };
    drop(listener);
    drop(shutdown_requests);
    drop(hosted);
    termination::finish(
        shutdown_reason,
        workers,
        http,
        &dispatcher,
        instance,
        configuration,
    )
    .await
}
fn report_worker(result: Result<Result<()>, tokio::task::JoinError>) {
    match result {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            tracing::error!("IPC connection failed");
            tracing::debug!(
                error = format!("{error:#}"),
                "IPC connection failure details"
            );
        }
        Err(error) if error.is_cancelled() => {}
        Err(error) => {
            tracing::error!("IPC connection task failed");
            tracing::debug!(%error, "IPC connection task failure details");
        }
    }
}
fn response_from(
    result: Result<Payload, impl core::borrow::Borrow<anyhow::Error>>,
    processing: Option<ProcessingTime>,
) -> Response {
    match result {
        Ok(payload) => Response::Ok {
            payload: Box::new(payload),
            processing,
        },
        Err(error) => {
            let failure = error.borrow();
            if let Some(rejection) = failure.downcast_ref::<RequestRejected>() {
                return Response::Rejected {
                    message: rejection.to_string(),
                    processing,
                };
            }
            tracing::error!("daemon request failed");
            tracing::debug!(
                error = format!("{failure:#}"),
                "daemon request failure details"
            );
            Response::Failed { processing }
        }
    }
}
fn recoverable_accept_error(error: &io::Error) -> bool {
    if matches!(
        error.kind(),
        io::ErrorKind::Interrupted
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::BrokenPipe
    ) {
        return true;
    }
    recoverable_platform_accept_error(error)
}
#[cfg(windows)]
fn recoverable_platform_accept_error(error: &io::Error) -> bool {
    use windows::Win32::Foundation::{
        ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_OPERATION_ABORTED, ERROR_PIPE_NOT_CONNECTED,
        WIN32_ERROR,
    };
    error.raw_os_error().is_some_and(|code| {
        matches!(
            WIN32_ERROR(code.cast_unsigned()),
            ERROR_BROKEN_PIPE | ERROR_NO_DATA | ERROR_OPERATION_ABORTED | ERROR_PIPE_NOT_CONNECTED
        )
    })
}
#[cfg(not(windows))]
const fn recoverable_platform_accept_error(_error: &io::Error) -> bool {
    false
}
async fn serve_connection(
    dispatcher: Arc<Dispatcher>,
    mut connection: ServerConnection,
    shutdown: mpsc::Sender<ServerConnection>,
    measure_processing: bool,
) -> Result<()> {
    while let Some(request) = tokio::select! {
        biased;
        () = shutdown.closed() => None,
        incoming = connection.receive_or_eof() => incoming?,
    } {
        if matches!(request, Request::Shutdown) {
            shutdown
                .send(connection)
                .await
                .map_err(|error| anyhow::anyhow!("failed to request daemon shutdown: {error}"))?;
            return Ok(());
        }
        let kind = RequestKind::from(&request);
        tracing::trace!(%kind, "received IPC request");
        let (result, processing) =
            time_consumption::capture(measure_processing, dispatcher.execute(request)).await?;
        let response = response_from(result, processing);
        tracing::trace!(%kind, "sending IPC response");
        connection.send(response).await?;
        tracing::trace!(%kind, "sent IPC response");
    }
    Ok(())
}
