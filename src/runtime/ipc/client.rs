use super::endpoint::ClientConnection;
use crate::foundation::config::Settings;
use crate::runtime::protocol::{Payload, Request, RequestKind, RequestRejected, Response};
use anyhow::{Context as _, Result};
use std::io;
pub(crate) struct DaemonClient {
    stream: ClientConnection,
}
impl core::fmt::Debug for DaemonClient {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("DaemonClient")
    }
}
impl DaemonClient {
    pub(crate) async fn connect(settings: &Settings) -> Result<Self> {
        let stream =
            crate::runtime::transport::connect(&settings.daemon.service_name, &settings.ipc)
                .await?;
        Ok(Self { stream })
    }
    pub(crate) async fn connect_if_running(settings: &Settings) -> Result<Option<Self>> {
        match Self::connect(settings).await {
            Ok(client) => Ok(Some(client)),
            Err(error) if endpoint_absent(&error) => Ok(None),
            Err(error) => Err(error),
        }
    }
    pub(crate) async fn connect_or_start(settings: &Settings) -> Result<Self> {
        if let Some(client) = Self::connect_if_running(settings).await? {
            return Ok(client);
        }
        super::service_control::execute(settings, super::service_control::Operation::Start).await?;
        Self::connect(settings).await
    }
    pub(crate) async fn call(&mut self, request: Request) -> Result<Payload> {
        let kind = RequestKind::from(&request);
        self.stream.send(request).await?;
        let response = self.stream.receive().await?;
        let (result, processing) = match response {
            Response::Ok {
                payload,
                processing,
            } => (payload.ensure_matches(kind), processing),
            Response::Rejected {
                message,
                processing,
            } => (Err(RequestRejected::new(message).into()), processing),
            Response::Failed { processing } => (
                Err(anyhow::anyhow!(
                    "daemon could not complete the {kind} request"
                )),
                processing,
            ),
        };
        if let Some(measurement) = processing {
            measurement.merge_current()?;
        }
        result
    }
}
pub(crate) fn run_daemon_launcher() -> Result<()> {
    let settings = crate::foundation::config::load()?;
    super::daemon_spawn::run_launcher(&settings.daemon.service_name)
}
pub(crate) async fn http_address(settings: &Settings) -> Result<core::net::SocketAddr> {
    let payload = probe(settings).await?.context("daemon is not running")?;
    let Payload::Pong { http_address } = payload else {
        anyhow::bail!("unexpected response to daemon ping");
    };
    http_address.context("daemon is offline")
}
pub(super) async fn probe(settings: &Settings) -> Result<Option<Payload>> {
    let Some(mut client) = DaemonClient::connect_if_running(settings).await? else {
        return Ok(None);
    };
    let pong = tokio::time::timeout(
        settings.ipc.setup_timeout()?,
        client.call(Request::Ping {
            require_offline: settings.daemon.offline,
        }),
    )
    .await
    .context("daemon did not respond to ping before the IPC setup timeout")??;
    Ok(Some(pong))
}
fn endpoint_absent(error: &anyhow::Error) -> bool {
    error.downcast_ref::<io::Error>().is_some_and(|source| {
        matches!(
            source.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
        )
    })
}
