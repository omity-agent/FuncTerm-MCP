use crate::runtime::protocol::{Peer, RequestRejected};
use alloc::sync::Arc;
use anyhow::{Context as _, Result, bail};
use axum::serve::Listener;
use core::net::{IpAddr, SocketAddr};
use if_addrs::{IfAddr, Interface};
use ipnet::IpNet;
use socket2::{Domain, Socket, Type};
use std::io;
use tokio::net::{TcpListener, TcpStream};

pub(crate) struct LocalListener {
    socket: TcpListener,
    pub(crate) address: SocketAddr,
}

impl LocalListener {
    pub(crate) fn bind(settings: &super::Settings) -> io::Result<Option<Self>> {
        if settings.daemon.offline {
            return Ok(None);
        }
        let ip = settings.mcp.http.bind_address;
        let address = SocketAddr::new(ip, 0);
        let socket = Socket::new(Domain::for_address(address), Type::STREAM, None)?;
        if address.is_ipv6() && address.ip().is_unspecified() {
            socket.set_only_v6(false)?;
        }
        #[cfg(unix)]
        socket.set_reuse_address(true)?;
        socket.set_nonblocking(true)?;
        socket.bind(&address.into())?;
        socket.listen(1024)?;
        let listener = TcpListener::from_std(socket.into())?;
        Ok(Some(Self {
            address: listener.local_addr()?,
            socket: listener,
        }))
    }
}

impl Listener for LocalListener {
    type Io = TcpStream;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (TcpStream, SocketAddr) {
        loop {
            let (stream, peer) = Listener::accept(&mut self.socket).await;
            match allowed(&stream, peer).await {
                Ok(true) => return (stream, peer),
                Ok(false) => {
                    tracing::warn!(%peer, "refused HTTP connection outside the local subnet");
                }
                Err(error) => tracing::error!(%error, "cannot verify HTTP peer"),
            }
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(self.address)
    }
}

async fn interfaces() -> Result<Vec<Interface>> {
    tokio::task::spawn_blocking(if_addrs::get_if_addrs)
        .await?
        .context("failed to enumerate network interfaces")
}

fn matches(interface: &Interface, peer: IpAddr) -> bool {
    if !interface.is_oper_up()
        || interface.is_loopback()
        || peer.is_multicast()
        || peer.is_unspecified()
    {
        return false;
    }
    let prefix = match interface.addr {
        IfAddr::V4(if_addrs::Ifv4Addr {
            prefixlen,
            ip: _,
            netmask: _,
            broadcast: _,
        })
        | IfAddr::V6(if_addrs::Ifv6Addr {
            prefixlen,
            ip: _,
            netmask: _,
            broadcast: _,
        }) => prefixlen,
    };
    let Ok(network) = IpNet::new(interface.ip(), prefix) else {
        return false;
    };
    if prefix == 0 || !network.contains(&peer) {
        return false;
    }
    if peer.is_ipv4() && prefix < 31 {
        return network.broadcast() != peer && network.network() != peer;
    }
    true
}

pub(super) async fn allowed(stream: &TcpStream, peer: SocketAddr) -> Result<bool> {
    let remote = peer.ip().to_canonical();
    if remote.is_loopback() {
        return Ok(true);
    }
    let local = stream.local_addr()?.ip().to_canonical();
    Ok(interfaces().await?.iter().any(|interface| {
        interface.ip() == remote || (interface.ip() == local && matches(interface, remote))
    }))
}

impl super::Client {
    pub(in crate::runtime::daemon) async fn destination(
        &self,
        target: IpAddr,
    ) -> Result<Option<Arc<Peer>>> {
        let ip = target.to_canonical();
        if ip.is_loopback() {
            return Ok(None);
        }
        let adapters = interfaces().await?;
        if adapters.iter().any(|interface| interface.ip() == ip) {
            return Ok(None);
        }
        let Some(local) = self.http_address else {
            bail!(RequestRejected::new(
                "remote tabs are disabled in offline mode"
            ));
        };
        let mut routes = adapters.iter().filter(|interface| matches(interface, ip));
        let Some(route) = routes.next() else {
            bail!(RequestRejected::new(format!(
                "{ip} is not on a directly connected subnet"
            )));
        };
        let mut destination = SocketAddr::new(ip, 0);
        if let SocketAddr::V6(mut address) = destination
            && address.ip().is_unicast_link_local()
        {
            if routes.any(|other| other.index != route.index) {
                bail!(RequestRejected::new(
                    "ambiguous link-local IPv6 address across interfaces"
                ));
            }
            address.set_scope_id(route.index.context("missing IPv6 interface index")?);
            destination = SocketAddr::V6(address);
        }
        let (port, instance) = self.discover(ip, local).await?;
        destination.set_port(port);
        Ok(Some(Arc::new(Peer {
            address: destination,
            instance,
        })))
    }
}
