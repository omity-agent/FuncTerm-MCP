use super::archive::{Archive, Position};
use super::{BlockingExecutor, Tab, TabSnapshot};
use crate::runtime::protocol::{
    CommandSnapshot, EndReason, KeyboardInput, RequestRejected, ViewResult,
};
use crate::runtime::session::manager::command::ManagedCommand;
use alloc::sync::Arc;
use anyhow::Result;
use core::time::Duration;
use dashmap::DashMap;
type RunningCommand = (Arc<Tab>, Arc<ManagedCommand>);
#[derive(Clone)]
enum Entry<T> {
    Live(T),
    Stored(Position),
}
pub(in crate::engine::runtime::session::manager) struct TabDirectory {
    tabs: DashMap<String, Entry<Arc<Tab>>>,
    commands: DashMap<String, Entry<RunningCommand>>,
    history: Arc<Archive>,
    blocking: BlockingExecutor,
}
impl TabDirectory {
    pub(in crate::engine::runtime::session::manager) fn new(
        blocking: BlockingExecutor,
    ) -> Result<Self> {
        Ok(Self {
            tabs: DashMap::new(),
            commands: DashMap::new(),
            history: Arc::new(Archive::new()?),
            blocking,
        })
    }
    pub(in crate::engine::runtime::session::manager) async fn close(
        &self,
        tab_id: &str,
    ) -> Result<()> {
        match self.require_tab(tab_id)? {
            Entry::Live(tab) => tab.close().await,
            Entry::Stored(_) => Ok(()),
        }
    }
    pub(in crate::engine::runtime::session::manager) fn insert(&self, tab: Arc<Tab>) {
        self.tabs.insert(tab.id().to_owned(), Entry::Live(tab));
    }
    pub(in crate::engine::runtime::session::manager) async fn manual_write(
        &self,
        tab_id: &str,
        input: KeyboardInput,
        wait_timeout: Duration,
    ) -> Result<ViewResult> {
        self.live_tab(tab_id)?
            .manual_write(input, wait_timeout)
            .await
    }
    pub(in crate::engine::runtime::session::manager) async fn run(
        self: &Arc<Self>,
        tab_id: &str,
        command: String,
        separate_output: bool,
        wait_timeout: Duration,
    ) -> Result<(String, ViewResult)> {
        let tab = self.live_tab(tab_id)?;
        let command_id = self.next_id("command-");
        let directory = Arc::clone(self);
        let managed = tab
            .with_operation(move |owner| {
                let started = owner.dispatch_command(command_id, &command, separate_output)?;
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
    pub(in crate::engine::runtime::session::manager) async fn view(
        &self,
        id: &str,
        wait_timeout: Duration,
    ) -> Result<ViewResult> {
        if let Some(entry) = self.tab(id) {
            return match entry {
                Entry::Live(tab) => tab.view(wait_timeout).await,
                Entry::Stored(position) => {
                    Ok(self.load::<TabSnapshot>(position).await?.into_view(false))
                }
            };
        }
        let command = self.commands.get(id).map(|entry| entry.value().clone());
        match command {
            Some(Entry::Live((owner, managed))) => owner.command_view(&managed, wait_timeout).await,
            Some(Entry::Stored(position)) => {
                let (tab_id, reason, snapshot): (String, EndReason, CommandSnapshot) =
                    self.load(position).await?;
                let shell = match self.require_tab(&tab_id)? {
                    Entry::Live(tab) => {
                        tab.with_operation(super::TabOperation::current_shell)
                            .await?
                    }
                    Entry::Stored(closed) => {
                        self.load::<TabSnapshot>(closed).await?.shell_view(false)
                    }
                };
                Ok(snapshot.into_view(shell, reason))
            }
            None => Err(RequestRejected::new(format!("unknown id {id}")).into()),
        }
    }
    fn store<T>(
        &self,
        index: &DashMap<String, Entry<T>>,
        id: &str,
        record: &impl serde::Serialize,
    ) {
        match self.history.store(record) {
            Ok(position) => {
                index.insert(id.to_owned(), Entry::Stored(position));
            }
            Err(error) => tracing::error!(%error,%id,"failed to archive session history"),
        }
    }
    async fn load<T>(&self, position: Position) -> Result<T>
    where
        T: serde::de::DeserializeOwned + Send + 'static,
    {
        let archive = Arc::clone(&self.history);
        self.blocking
            .run(move |_permit| archive.load(position))
            .await
    }
    pub(super) fn active_tabs(&self) -> Vec<Arc<Tab>> {
        self.tabs
            .iter()
            .filter_map(|entry| match entry.value().clone() {
                Entry::Live(tab) if tab.has_session() => Some(tab),
                Entry::Live(_) | Entry::Stored(_) => None,
            })
            .collect()
    }
    pub(in crate::engine::runtime::session::manager) fn next_tab_id(&self) -> String {
        self.next_id("tab-")
    }
    fn live_tab(&self, id: &str) -> Result<Arc<Tab>> {
        match self.require_tab(id)? {
            Entry::Live(tab) => Ok(tab),
            Entry::Stored(_) => Err(closed_tab(id).into()),
        }
    }
    fn require_tab(&self, tab_id: &str) -> Result<Entry<Arc<Tab>>> {
        self.tab(tab_id).ok_or_else(|| {
            RequestRejected::new(format!(
                "Unknown Tab ID \"{tab_id}\", The ID does not exist, or the Tab has been reclaimed."
            ))
            .into()
        })
    }
    fn tab(&self, id: &str) -> Option<Entry<Arc<Tab>>> {
        self.tabs.get(id).map(|entry| entry.value().clone())
    }
    fn next_id(&self, prefix: &str) -> String {
        loop {
            let id = format!("{prefix}{}", crate::foundation::contract::random_suffix());
            if !self.tabs.contains_key(&id) && !self.commands.contains_key(&id) {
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
            directory.store(&directory.tabs, self.id(), snapshot);
        }
    }
    pub(in crate::engine::runtime::session::manager) fn archive_command(
        &self,
        id: &str,
        reason: EndReason,
        snapshot: &CommandSnapshot,
    ) {
        if let Some(directory) = self.directory.upgrade()
            && directory.commands.contains_key(id)
        {
            directory.store(&directory.commands, id, &(self.id(), reason, snapshot));
        }
    }
}
