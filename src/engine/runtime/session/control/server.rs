use super::Hub;
use crate::foundation::config::IpcSettings;
use crate::shell::{frame::ShellRoute, shims};
use alloc::sync::Arc;
use anyhow::{Context as _, Result, ensure};
use futures_util::{SinkExt as _, StreamExt as _};
use interprocess::local_socket::{GenericFilePath, ListenerOptions, tokio::prelude::*};
use std::ffi::OsString;
#[cfg(unix)]
use std::path::Path;
use tokio::task::{JoinHandle, JoinSet};
use tokio_util::codec::{Framed, LinesCodec};
pub(in crate::engine::runtime::session) struct Control {
    pub(in crate::engine::runtime::session) hub: Arc<Hub>,
    worker: JoinHandle<()>,
}
impl Control {
    pub(in crate::engine::runtime::session) fn bind(
        route: ShellRoute,
        variables: &mut Vec<(OsString, OsString)>,
        settings: &IpcSettings,
        host: Arc<super::Host>,
        #[cfg(unix)] root: &Path,
        #[cfg(unix)] identity: &crate::foundation::privileges::ShellIdentity,
    ) -> Result<Self> {
        let key = nanoid::nanoid!().to_string();
        let name = nanoid::nanoid!();
        #[cfg(windows)]
        let path = format!(r"\\.\pipe\functerm-{name}");
        #[cfg(unix)]
        let path =
            crate::foundation::filesystem::path_text(&root.join(name.as_str()), "shell socket")?;
        let options = ListenerOptions::new().name(path.as_str().to_fs_name::<GenericFilePath>()?);
        #[cfg(windows)]
        let listener = {
            use interprocess::os::windows::local_socket::ListenerOptionsExt as _;
            options
                .security_descriptor(crate::runtime::ipc::object_security::descriptor(settings)?)
                .create_tokio()?
        };
        #[cfg(unix)]
        let listener = {
            let socket = options.create_tokio()?;
            identity.secure_socket(Path::new(&path))?;
            socket
        };
        variables.push((
            shims::HOST_SERVICE_ENV.into(),
            host.service_name.as_str().into(),
        ));
        variables.push((shims::CONTROL_ENV.into(), path.into()));
        variables.push((shims::KEY_ENV.into(), key.clone().into()));
        let marker = nanoid::nanoid!().to_string();
        variables.push((shims::MARKER_ENV.into(), marker.clone().into()));
        let hub = Arc::new(Hub::new(route, marker, host));
        let shared = Arc::clone(&hub);
        let limit = settings.max_frame_bytes;
        let worker = tokio::spawn(async move {
            let mut peers = JoinSet::new();
            loop {
                tokio::select! {
                    accepted=listener.accept()=>{
                        let stream=match accepted {
                            Ok(stream)=>stream,
                            Err(error)=>{
                                tracing::error!(%error,"shell control listener failed");
                                break;
                            }
                        };
                        let channel=Arc::clone(&shared);
                        let secret=key.clone();
                        peers.spawn(async move{serve(stream,channel,&secret,limit).await});
                    }
                    Some(result)=peers.join_next(),if !peers.is_empty()=>{
                        match result {
                            Ok(Ok(()))=>{}
                            Ok(Err(error))=>tracing::warn!(%error,"shell control connection failed"),
                            Err(error)=>tracing::error!(%error,"shell control task failed"),
                        }
                    }
                }
            }
        });
        Ok(Self { hub, worker })
    }
}
impl Drop for Control {
    fn drop(&mut self) {
        self.worker.abort();
    }
}
async fn serve(stream: LocalSocketStream, hub: Arc<Hub>, key: &str, limit: usize) -> Result<()> {
    let mut lines = Framed::new(stream, LinesCodec::new_with_max_length(limit));
    let login = lines.next().await.context("missing shell login")??;
    let (secret, id) = login.split_once(' ').context("invalid shell login")?;
    ensure!(secret == key, "shell authentication failed");
    let frame = id.parse()?;
    while let Some(line) = lines.next().await {
        let request = sonic_rs::from_str(&line?)?;
        if let crate::engine::command_state::Request::Daemon {
            service_name,
            force,
            restart,
        } = request
        {
            use crate::engine::command_state::DaemonReply;
            let response = if service_name != hub.host.service_name {
                DaemonReply::OtherService
            } else if !force {
                DaemonReply::ForceRequired
            } else if let Ok(permit) = hub.host.requests.try_reserve() {
                let settled = {
                    let state = hub.state.lock();
                    ensure!(state.route.frame.id() == frame, "inactive shell frame");
                    state
                        .active
                        .as_ref()
                        .map(|active| active.record.settled.listen())
                };
                lines
                    .send(sonic_rs::to_string(&DaemonReply::Accepted)?)
                    .await?;
                permit.send(super::HostedShutdown { settled, restart });
                continue;
            } else {
                DaemonReply::Busy
            };
            lines.send(sonic_rs::to_string(&response)?).await?;
            continue;
        }
        let reply = tokio::select! {
            response=hub.handle(frame,request)=>response?,
            next=lines.next()=> {
                ensure!(next.is_none(),"unexpected pipelined control request");
                break;
            }
        };
        lines.send(sonic_rs::to_string(&reply)?).await?;
    }
    Ok(())
}
