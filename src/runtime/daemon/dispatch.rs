use super::resource_alerts::ResourceMonitor;
use crate::foundation::config::Settings;
use crate::runtime::protocol::{Payload, Request, RequestRejected};
use crate::session::Manager;
use alloc::sync::Arc;
use anyhow::{Result, bail};
use core::net::IpAddr;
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
    pub(crate) async fn execute(&self, mut request: Request) -> Result<Payload> {
        if let Some(target_device) = request.take_target()?
            && let Some(destination) = self.remote.destination(target_device).await?
        {
            return self.remote.forward(destination, request).await;
        }
        self.local(request).await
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
            } => Payload::TabCreated {
                tab_id: manager.new_tab(spec)?,
            },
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

impl Request {
    #[expect(
        clippy::pattern_type_mismatch,
        reason = "strip the device suffix in place without cloning the request"
    )]
    fn take_target(&mut self) -> Result<Option<IpAddr>> {
        let id = match self {
            Self::Ping { require_offline: _ } | Self::Shutdown => return Ok(None),
            Self::NewTab {
                target_device,
                spec: _,
            } => return Ok(target_device.take()),
            Self::Close { tab_id }
            | Self::Run {
                tab_id,
                command: _,
                separate_output: _,
                wait_timeout: _,
            }
            | Self::ManualWrite {
                tab_id,
                input: _,
                wait_timeout: _,
            } => tab_id,
            Self::View {
                id,
                wait_timeout: _,
                start_token: _,
            } => id,
        };
        let Some((local, suffix)) = id.split_once('@') else {
            return Ok(None);
        };
        let target_device = suffix
            .parse::<IpAddr>()
            .map_err(|_error| RequestRejected::new("invalid remote ID"))?;
        id.truncate(local.len());
        Ok(Some(target_device))
    }
}
