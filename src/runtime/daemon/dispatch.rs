use super::resource_alerts::ResourceMonitor;
use crate::foundation::config::Settings;
use crate::runtime::protocol::{
    Failure, Payload, Request, RequestKind, RequestRejected, RuntimeFailure,
};
use crate::session::Manager;
use alloc::sync::Arc;
use anyhow::{Result, bail};

pub(crate) struct Dispatcher {
    pub(super) remote: super::lan::Client,
    manager: Arc<Manager>,
    resources: Option<ResourceMonitor>,
}
impl Dispatcher {
    pub(super) fn new(
        settings: Settings,
        host: Arc<crate::session::Host>,
        http_address: Option<core::net::SocketAddr>,
    ) -> Result<Self> {
        let remote = super::lan::Client::new(&settings, http_address)?;
        let resource_settings = settings.daemon.resource_alerts;
        let manager = Arc::new(Manager::new(settings, host)?);
        Ok(Self {
            remote,
            manager,
            resources: ResourceMonitor::start(resource_settings),
        })
    }
    pub(super) async fn shutdown(&self) -> Result<()> {
        let (sessions, discovery) = tokio::join!(self.manager.shutdown(), self.remote.shutdown());
        sessions.and(discovery)
    }
    pub(crate) async fn execute(&self, request: Request) -> Result<Payload, Failure> {
        let kind = RequestKind::from(&request);
        self.route(request)
            .await
            .map_err(|error| Failure::capture(&error, RuntimeFailure::Request(kind)))
    }
    async fn route(&self, mut request: Request) -> Result<Payload> {
        let tabs = &self.manager.tabs;
        #[expect(
            clippy::pattern_type_mismatch,
            reason = "take the target without copying the request body"
        )]
        let destination = match &mut request {
            Request::NewTab {
                target_device,
                spec: _,
            } => match target_device.take() {
                Some(ip) => self.remote.destination(ip).await?,
                None => None,
            },
            Request::Close { tab_id }
            | Request::Run {
                tab_id,
                command: _,
                separate_output: _,
                wait_timeout: _,
            }
            | Request::ManualWrite {
                tab_id,
                input: _,
                wait_timeout: _,
            } => tabs.remote_tab(tab_id),
            Request::View {
                id,
                wait_timeout: _,
                start_token: _,
            } => tabs.remote_view(id),
            Request::Ping { require_offline: _ } | Request::Shutdown => None,
        };
        let Some(peer) = destination else {
            return self.local(request).await;
        };
        let payload = self.remote.forward(&peer, request).await?;
        tabs.track_remote(&payload, peer)
            .map_err(|error| error.context(RuntimeFailure::PeerResponse))?;
        Ok(payload)
    }
    pub(super) async fn local(&self, request: Request) -> Result<Payload> {
        let manager = &self.manager;
        let mut payload = match request {
            Request::Ping { require_offline } => {
                if require_offline && self.remote.http_address.is_some() {
                    bail!(RequestRejected::new(
                        "daemon is online; use daemon restart --offline to disable network access"
                    ));
                }
                Payload::Pong {
                    http_address: self.remote.http_address,
                }
            }
            Request::Shutdown => bail!("shutdown requests require daemon lifecycle control"),
            Request::Close { tab_id } => {
                manager.tabs.close(&tab_id).await?;
                Payload::TabClosed { tab_id }
            }
            Request::NewTab {
                target_device: _,
                spec,
            } => {
                let (tab_id, shell_type) = manager.new_tab(spec).await?;
                Payload::TabCreated { tab_id, shell_type }
            }
            Request::ManualWrite {
                tab_id,
                input,
                wait_timeout,
            } => {
                let view = manager
                    .tabs
                    .manual_write(&tab_id, input, wait_timeout)
                    .await?;
                Payload::KeyboardWritten { view }
            }
            Request::Run {
                tab_id,
                command,
                separate_output,
                wait_timeout,
            } => {
                let (command_id, view) = manager
                    .tabs
                    .run(&tab_id, command, separate_output, wait_timeout)
                    .await?;
                Payload::CommandAccepted { command_id, view }
            }
            Request::View {
                id,
                wait_timeout,
                start_token,
            } => Payload::View(manager.view(&id, wait_timeout, start_token).await?),
        };
        if let Some(resources) = self.resources.as_ref() {
            resources.annotate(&mut payload);
        }
        Ok(payload)
    }
}
