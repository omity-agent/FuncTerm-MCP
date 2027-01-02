mod discovery;
mod envelope;
mod handler;
pub(crate) use handler::router;
mod subnet;

use super::dispatch::Dispatcher;
use crate::foundation::config::Settings;
use crate::runtime::protocol::{
    Failure, Payload, Peer, Request, RequestKind, RequestRejected, RuntimeFailure,
};
use anyhow::{Context as _, Result, ensure};
use axum::{
    body::{Body, to_bytes},
    http::{StatusCode, header},
};
use core::{net::SocketAddr, time::Duration};
use envelope::Launch;
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
pub(crate) use subnet::LocalListener;
use tokio::net::TcpStream;

const ENDPOINT: &str = "/functerm/tabs";
const INSTANCE: &str = "x-functerm-instance";
const MIME: &str = "application/msgpack";
type Reply = Result<Payload, Failure>;

pub(super) struct Client {
    pub(super) http_address: Option<SocketAddr>,
    instance: String,
    discovery: tokio::sync::OnceCell<discovery::Discovery>,
    setup_timeout: Duration,
    timeout: Duration,
    maximum: usize,
}

impl Client {
    pub(super) fn new(settings: &Settings, http_address: Option<SocketAddr>) -> Result<Self> {
        let instance = crate::foundation::contract::random_suffix().to_string();
        let setup_timeout = settings.ipc.setup_timeout()?;
        let discovery = http_address
            .filter(|address| !address.ip().to_canonical().is_loopback())
            .and_then(
                |address| match discovery::Discovery::start(address, &instance) {
                    Ok(active) => Some(active),
                    Err(error) => {
                        tracing::error!(%error, "cannot start LAN discovery");
                        None
                    }
                },
            );
        Ok(Self {
            http_address,
            instance,
            discovery: tokio::sync::OnceCell::new_with(discovery),
            setup_timeout,
            timeout: setup_timeout
                .checked_add(Duration::try_from_secs_f64(
                    settings.shell.startup_timeout_seconds,
                )?)
                .context("remote setup timeout overflow")?,
            maximum: settings.ipc.max_frame_bytes,
        })
    }

    pub(super) async fn shutdown(&self) -> Result<()> {
        if let Some(active) = self.discovery.get() {
            tokio::time::timeout(self.setup_timeout, active.stop())
                .await
                .context("mDNS shutdown timed out")??;
        }
        Ok(())
    }

    pub(super) async fn forward(&self, peer: &Peer, request: Request) -> Result<Payload> {
        let address = peer.address;
        let kind = RequestKind::from(&request);
        let timeout = self
            .timeout
            .checked_add(request.wait_budget())
            .ok_or_else(|| RequestRejected::new("remote timeout overflow"))?;
        let outbound = request.map_tab(|spec| Ok(Launch::from(spec)))?;
        let reply = tokio::time::timeout(timeout, self.exchange(address, &peer.instance, outbound))
            .await
            .map_err(|_elapsed| RequestRejected::new(format!("request to {address} timed out")))?
            .map_err(|error| {
                RequestRejected::new(format!(
                    "cannot contact FuncTerm Daemon at {address}: {error:#}"
                ))
            })?;
        reply
            .map_err(Failure::into_error)?
            .ensure_matches(kind)
            .context(RuntimeFailure::PeerResponse)
    }

    async fn exchange(
        &self,
        address: SocketAddr,
        instance: &str,
        request: Request<Launch>,
    ) -> Result<Reply> {
        let stream = TcpStream::connect(address).await?;
        ensure!(
            subnet::allowed(&stream, address).await?,
            "connection left the local subnet"
        );
        let (mut sender, connection) = http1::handshake(TokioIo::new(stream)).await?;
        tokio::spawn(async move {
            if let Err(error) = connection.await {
                tracing::debug!(%error, "remote tab connection ended");
            }
        });
        let host = SocketAddr::new(address.ip(), address.port()).to_string();
        let probe = hyper::Request::head(ENDPOINT)
            .header(header::HOST, &host)
            .body(Body::empty())?;
        let identity = sender.send_request(probe).await?;
        ensure!(
            identity.status() == StatusCode::OK
                && identity
                    .headers()
                    .get(INSTANCE)
                    .is_some_and(|value| value == instance),
            "discovered FuncTerm instance does not match the listener"
        );
        sender.ready().await?;
        let message = hyper::Request::post(ENDPOINT)
            .header(header::HOST, host)
            .header(header::CONTENT_TYPE, MIME)
            .header(header::CONNECTION, "close")
            .body(Body::from(rmp_serde::to_vec(&request)?))?;
        let response = sender.send_request(message).await?;
        ensure!(
            response.status() == StatusCode::OK,
            "HTTP {}",
            response.status()
        );
        let data = to_bytes(Body::new(response.into_body()), self.maximum).await?;
        Ok(rmp_serde::from_slice(&data)?)
    }
}
