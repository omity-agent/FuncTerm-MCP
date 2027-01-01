use super::archive::{Archive, ArchivedTab, Position};
use super::registration::{Registration, TabHandle};
use super::{BlockingExecutor, Tab, TabSnapshot};
use crate::runtime::protocol::{
    CommandSnapshot, EndReason, KeyboardInput, RequestRejected, ViewResult,
};
use crate::session::command::ManagedCommand;
use alloc::sync::Arc;
use anyhow::Result;
use core::time::Duration;
use dashmap::DashMap;
use tokio_util::sync::CancellationToken;
type TabEntry = Entry<TabHandle, ArchivedTab>;
type CommandEntry = Entry<(Arc<Tab>, Arc<ManagedCommand>), Position>;
#[derive(Clone)]
enum Entry<T, S> {
    Live(T),
    Stored(S),
}
pub(crate) struct TabDirectory {
    tabs: DashMap<String, TabEntry>,
    commands: DashMap<String, CommandEntry>,
    history: Arc<Archive>,
}
impl TabDirectory {
    pub(in crate::session) fn new(blocking: BlockingExecutor) -> Result<Self> {
        Ok(Self {
            tabs: DashMap::new(),
            commands: DashMap::new(),
            history: Arc::new(Archive::new(blocking)?),
        })
    }
    pub(crate) async fn close(&self, tab_id: &str) -> Result<()> {
        match self.require_tab(tab_id)? {
            Entry::Live(tab) => tab.close().await,
            Entry::Stored(_) => Ok(()),
        }
    }
    pub(in crate::session) fn reserve(
        &self,
        stopping: CancellationToken,
    ) -> (String, Registration) {
        loop {
            let id = format!("tab-{}", crate::foundation::contract::random_suffix());
            if let dashmap::mapref::entry::Entry::Vacant(slot) = self.tabs.entry(id.clone()) {
                let (registration, handle) = Registration::new(stopping);
                slot.insert(Entry::Live(handle));
                return (id, registration);
            }
        }
    }
    pub(crate) async fn manual_write(
        &self,
        tab_id: &str,
        input: KeyboardInput,
        wait_timeout: Duration,
    ) -> Result<ViewResult> {
        self.live_tab(tab_id)
            .await?
            .manual_write(input, wait_timeout)
            .await
    }
    pub(crate) async fn run(
        self: &Arc<Self>,
        tab_id: &str,
        command: String,
        separate_output: bool,
        wait_timeout: Duration,
    ) -> Result<(String, ViewResult)> {
        let tab = self.live_tab(tab_id).await?;
        let command_id = self.next_command_id();
        let directory = Arc::clone(self);
        let managed = tab
            .with_operation(move |owner| {
                let started = owner.dispatch_command(command_id, command, separate_output)?;
                directory.commands.insert(
                    started.id().to_owned(),
                    Entry::Live((Arc::clone(owner), Arc::clone(&started))),
                );
                Ok(started)
            })
            .await?;
        let view = tab.command_view(&managed, wait_timeout).await?;
        Ok((managed.id().to_owned(), view))
    }
    pub(in crate::session) async fn view(
        &self,
        id: &str,
        wait_timeout: Duration,
    ) -> Result<ViewResult> {
        if let Some(entry) = self.tab(id) {
            return match entry {
                Entry::Live(handle) => handle.ready(id).await?.view(wait_timeout).await,
                Entry::Stored(position) => Ok(self
                    .history
                    .read(move |archive| archive.load_tab(position))
                    .await?
                    .into_view()),
            };
        }
        let command = self.commands.get(id).map(|entry| entry.value().clone());
        match command {
            Some(Entry::Live((owner, managed))) => owner.command_view(&managed, wait_timeout).await,
            Some(Entry::Stored(position)) => {
                let (tab_id, reason, snapshot): (String, EndReason, CommandSnapshot) = self
                    .history
                    .read(move |archive| archive.load(position))
                    .await?;
                let shell = match self.require_tab(&tab_id)? {
                    Entry::Live(tab) => {
                        tab.ready(&tab_id)
                            .await?
                            .with_operation(super::TabOperation::current_shell)
                            .await?
                    }
                    Entry::Stored(closed) => {
                        self.history
                            .read(move |archive| archive.load(closed.shell))
                            .await?
                    }
                };
                Ok(snapshot.into_view(shell, reason))
            }
            None => Err(RequestRejected::new(format!("unknown id {id}")).into()),
        }
    }
    fn publish<T, S>(index: &DashMap<String, Entry<T, S>>, id: &str, stored: Result<S>) {
        match stored {
            Ok(position) => {
                index.insert(id.to_owned(), Entry::Stored(position));
            }
            Err(error) => {
                tracing::error!(%id, "failed to archive session history");
                tracing::debug!(%error, %id, "session archive failure details");
            }
        }
    }
    pub(super) fn active_tabs(&self) -> Vec<Arc<Tab>> {
        self.tabs
            .iter()
            .filter_map(|entry| match entry.value().clone() {
                Entry::Live(handle) => handle.active(),
                Entry::Stored(_) => None,
            })
            .collect()
    }
    async fn live_tab(&self, id: &str) -> Result<Arc<Tab>> {
        match self.require_tab(id)? {
            Entry::Live(handle) => handle.ready(id).await,
            Entry::Stored(_) => Err(closed_tab(id).into()),
        }
    }
    fn require_tab(&self, tab_id: &str) -> Result<TabEntry> {
        self.tab(tab_id).ok_or_else(|| {
            RequestRejected::new(format!(
                "Unknown Tab ID \"{tab_id}\", The ID does not exist, or the Tab has been reclaimed."
            ))
            .into()
        })
    }
    fn tab(&self, id: &str) -> Option<TabEntry> {
        self.tabs.get(id).map(|entry| entry.value().clone())
    }
    fn next_command_id(&self) -> String {
        loop {
            let id = format!("command-{}", crate::foundation::contract::random_suffix());
            if !self.commands.contains_key(&id) {
                return id;
            }
        }
    }
}
pub(super) fn closed_tab(id: &str) -> RequestRejected {
    RequestRejected::new(format!(
        "\"{id}\" exists in the records, but the tab has been closed. Did you run an exit command within it?"
    ))
}
impl Tab {
    pub(super) fn archive_tab(&self, snapshot: &TabSnapshot) {
        if let Some(directory) = self.directory.upgrade() {
            TabDirectory::publish(
                &directory.tabs,
                self.id(),
                directory.history.store_tab(snapshot),
            );
        }
    }
    pub(in crate::session) fn archive_command(
        &self,
        id: &str,
        reason: EndReason,
        snapshot: &CommandSnapshot,
    ) {
        if let Some(directory) = self.directory.upgrade()
            && directory.commands.contains_key(id)
        {
            TabDirectory::publish(
                &directory.commands,
                id,
                directory.history.store(&(self.id(), reason, snapshot)),
            );
        }
    }
}
