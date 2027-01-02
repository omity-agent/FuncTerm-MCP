use super::Client;
use crate::foundation::RequestRejected;
use alloc::collections::BTreeMap;
use anyhow::{Context as _, Result, ensure};
use core::net::{IpAddr, SocketAddr};
use mdns_sd::{IfKind, ResolvedService, ServiceDaemon, ServiceEvent, ServiceInfo};
use tokio::sync::watch;

const SERVICE: &str = "_functerm._tcp.local.";
type Records = BTreeMap<String, Box<ResolvedService>>;

pub(super) struct Discovery {
    daemon: ServiceDaemon,
    records: watch::Receiver<Records>,
}

impl Discovery {
    pub(super) fn start(address: SocketAddr, instance: &str) -> Result<Self> {
        let daemon = ServiceDaemon::new()?;
        let (updates, records) = watch::channel(Records::new());
        let discovery = Self { daemon, records };
        if !address.ip().to_canonical().is_loopback() {
            discovery
                .daemon
                .register(advertisement(address, instance)?)?;
        }
        let events = discovery.daemon.browse(SERVICE)?;
        tokio::spawn(async move {
            while let Ok(event) = events.recv_async().await {
                match event {
                    ServiceEvent::ServiceResolved(service) => updates.send_modify(|entries| {
                        entries.insert(service.fullname.clone(), service);
                    }),
                    ServiceEvent::ServiceRemoved(_, name) => updates.send_modify(|entries| {
                        entries.remove(&name);
                    }),
                    ServiceEvent::SearchStopped(_) => return,
                    ServiceEvent::ServiceFound(_, _) | ServiceEvent::SearchStarted(_) => {}
                    other => tracing::debug!(?other, "unexpected discovery event"),
                }
            }
        });
        Ok(discovery)
    }

    pub(super) async fn stop(&self) -> Result<()> {
        self.daemon.shutdown()?.recv_async().await?;
        Ok(())
    }

    async fn resolve(&self, ip: IpAddr) -> Result<(u16, String)> {
        let mut records = self.records.clone();
        loop {
            let resolved = find_peer(&records.borrow_and_update(), ip)?;
            if let Some(peer) = resolved {
                return Ok(peer);
            }
            records.changed().await.context("mDNS discovery stopped")?;
        }
    }
}

fn find_peer(entries: &Records, ip: IpAddr) -> Result<Option<(u16, String)>> {
    let mut matches = entries.values().filter(|service| {
        service.port != 0
            && service
                .addresses
                .iter()
                .any(|addr| addr.to_ip_addr().to_canonical() == ip)
    });
    let Some(service) = matches.next() else {
        return Ok(None);
    };
    ensure!(
        matches.next().is_none(),
        "multiple FuncTerm daemons advertise {ip}"
    );
    let (instance, _) = service
        .fullname
        .split_once('.')
        .context("invalid FuncTerm service name")?;
    Ok(Some((service.port, instance.to_owned())))
}

fn advertisement(address: SocketAddr, instance: &str) -> Result<ServiceInfo> {
    let host = format!("functerm-{instance}.local.");
    let ip = address.ip().to_canonical();
    let port = address.port();
    if ip.is_unspecified() {
        let mut info =
            ServiceInfo::new(SERVICE, instance, &host, (), port, None)?.enable_addr_auto();
        if ip.is_ipv4() {
            info.set_interfaces(vec![IfKind::IPv4]);
        }
        return Ok(info);
    }
    let mut info = ServiceInfo::new(SERVICE, instance, &host, ip, port, None)?;
    info.set_interfaces(vec![IfKind::Addr(ip)]);
    Ok(info)
}

impl Client {
    pub(super) async fn discover(&self, ip: IpAddr, local: SocketAddr) -> Result<(u16, String)> {
        let lookup = async {
            let discovery = self
                .discovery
                .get_or_try_init(|| async { Discovery::start(local, &self.instance) })
                .await?;
            discovery.resolve(ip).await
        };
        tokio::time::timeout(self.setup_timeout, lookup)
            .await
            .map_err(|_elapsed| {
                RequestRejected::new(format!("no FuncTerm daemon discovered at {ip} via mDNS"))
            })?
            .map_err(|error| {
                RequestRejected::new(format!("cannot discover FuncTerm at {ip}: {error:#}")).into()
            })
    }
}
