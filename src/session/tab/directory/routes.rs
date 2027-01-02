use super::{Entry, TabDirectory};
use crate::runtime::protocol::{Payload, Peer};
use alloc::sync::Arc;
use anyhow::{Result, ensure};
use dashmap::DashMap;

impl TabDirectory {
    pub(crate) fn remote_tab(&self, id: &str) -> Option<Arc<Peer>> {
        lookup(&self.tabs, id)
    }

    pub(crate) fn remote_view(&self, id: &str) -> Option<Arc<Peer>> {
        if id.starts_with("command-") {
            lookup(&self.commands, id)
        } else {
            self.remote_tab(id)
        }
    }

    pub(crate) fn track_remote(&self, payload: &Payload, peer: Arc<Peer>) -> Result<()> {
        #[expect(
            clippy::pattern_type_mismatch,
            reason = "borrow identifiers without moving the response"
        )]
        match payload {
            Payload::TabCreated {
                tab_id: id,
                shell_type: _,
            } => register(&self.tabs, id, "tab-", peer),
            Payload::CommandAccepted {
                command_id: id,
                view: _,
            } => register(&self.commands, id, "command-", peer),
            Payload::TabClosed { tab_id: _ }
            | Payload::KeyboardWritten { view: _ }
            | Payload::View(_) => Ok(()),
            Payload::Pong { http_address: _ } | Payload::ShutdownComplete => {
                anyhow::bail!("unexpected daemon control response")
            }
        }
    }
}

fn lookup<T, S>(records: &DashMap<String, Entry<T, S>>, id: &str) -> Option<Arc<Peer>> {
    let entry = records.get(id)?;
    #[expect(
        clippy::pattern_type_mismatch,
        reason = "clone only the peer handle while holding the directory lock"
    )]
    match entry.value() {
        Entry::Remote(peer) => Some(Arc::clone(peer)),
        Entry::Live(_) | Entry::Stored(_) => None,
    }
}

fn register<T, S>(
    records: &DashMap<String, Entry<T, S>>,
    id: &str,
    prefix: &str,
    peer: Arc<Peer>,
) -> Result<()> {
    ensure!(
        id.strip_prefix(prefix)
            .is_some_and(|suffix| suffix.len() == 12
                && suffix
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())),
        "invalid remote ID"
    );
    let dashmap::mapref::entry::Entry::Vacant(slot) = records.entry(id.to_owned()) else {
        anyhow::bail!("remote ID already in use");
    };
    slot.insert(Entry::Remote(peer));
    Ok(())
}
