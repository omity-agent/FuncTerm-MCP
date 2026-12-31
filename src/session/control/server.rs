use super::Hub;
use crate::foundation::config::IpcSettings;
use crate::runtime::bridge::{DaemonReply, Request};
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
#[cfg(unix)]
fn socket_path(root: &Path, name: &str) -> Result<(String, Option<tempfile::TempDir>)> {
    use std::os::unix::{fs::PermissionsExt as _, net::SocketAddr};
    let mut path = root.join(name);
    let directory = if SocketAddr::from_pathname(&path).is_ok() {
        None
    } else {
        let short = tempfile::Builder::new()
            .prefix("functerm-")
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")
            .context("failed to create private shell socket directory")?;
        path = short.path().join(name);
        Some(short)
    };
    Ok((
        crate::foundation::filesystem::path_text(&path, "shell socket")?,
        directory,
    ))
}
#[cfg(all(test, unix))]
#[test]
fn long_socket_paths_use_a_private_directory_only_when_needed() -> Result<()> {
    use std::os::unix::{fs::PermissionsExt as _, net::UnixListener};
    let name = nanoid::nanoid!();
    let root = Path::new("/tmp");
    let (short, original_directory) = socket_path(root, name.as_str())?;
    assert_eq!(Path::new(&short), root.join(name.as_str()));
    assert!(original_directory.is_none());
    let long = root.join("目录".repeat(24));
    let (path, fallback) = socket_path(&long, name.as_str())?;
    let directory = fallback.context("expected a short socket directory")?;
    let parent = directory.path().to_owned();
    assert_eq!(parent.join(name.as_str()), Path::new(&path));
    assert_eq!(parent.metadata()?.permissions().mode() & 0o077, 0);
    drop(UnixListener::bind(path)?);
    drop(directory);
    assert!(!parent.try_exists()?);
    Ok(())
}
pub(in crate::session) struct Control {
    pub(in crate::session) hub: Arc<Hub>,
    worker: JoinHandle<()>,
}
impl Control {
    pub(in crate::session) fn bind(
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
        let (path, socket_directory) = socket_path(root, name.as_str())?;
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
            let socket = options
                .create_tokio()
                .context("failed to bind shell control socket")?;
            identity.secure_socket(
                Path::new(&path),
                socket_directory.as_ref().map(tempfile::TempDir::path),
            )?;
            socket
        };
        variables.push((
            shims::HOST_SERVICE_ENV.into(),
            host.service_name.as_str().into(),
        ));
        variables.push((shims::CONTROL_ENV.into(), path.into()));
        variables.push((shims::KEY_ENV.into(), key.clone().into()));
        let hub = Arc::new(Hub::new(route, host));
        let shared = Arc::clone(&hub);
        let limit = settings.max_frame_bytes;
        let worker = tokio::spawn(async move {
            #[cfg(unix)]
            let _socket_directory = socket_directory;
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
        if let Request::Daemon(control) = request {
            match hub.prepare_shutdown(frame, &control) {
                Ok(commit) => {
                    lines
                        .send(sonic_rs::to_string(&DaemonReply::Accepted)?)
                        .await?;
                    commit();
                }
                Err(reply) => lines.send(sonic_rs::to_string(&reply)?).await?,
            }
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
