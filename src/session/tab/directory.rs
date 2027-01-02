mod routes;
use super::registration::{Registration, TabHandle};
use super::{BlockingExecutor, Tab, TabSnapshot};
use crate::output::{OutputRef, OutputStore};
use crate::runtime::protocol::{KeyboardInput, RequestRejected, ShellView, ViewResult};
use crate::session::command::{ManagedCommand, SettledCommand};
use alloc::sync::Arc;
use anyhow::Result;
use core::time::Duration;
use dashmap::DashMap;
use tokio_util::sync::CancellationToken;
type TabEntry = Entry<TabHandle, Arc<ArchivedTab>>;
type CommandEntry = Entry<(Arc<Tab>, Arc<ManagedCommand>), (String, Arc<SettledCommand>)>;
struct ArchivedTab {
    shell: ShellView,
    screen: OutputRef,
}
#[derive(Clone)]
enum Entry<T, S> {
    Live(T),
    Stored(S),
    Remote(Arc<crate::runtime::protocol::Peer>),
}
pub(crate) struct TabDirectory {
    tabs: DashMap<String, TabEntry>,
    commands: DashMap<String, CommandEntry>,
    blocking: BlockingExecutor,
    store: Arc<OutputStore>,
}
impl TabDirectory {
    pub(in crate::session) fn new(blocking: BlockingExecutor, store: Arc<OutputStore>) -> Self {
        Self {
            tabs: DashMap::new(),
            commands: DashMap::new(),
            blocking,
            store,
        }
    }
    pub(crate) async fn close(&self, tab_id: &str) -> Result<()> {
        match self.require_tab(tab_id)? {
            Entry::Live(tab) => tab.close().await,
            Entry::Stored(_) => Ok(()),
            Entry::Remote(_) => Err(unknown_tab(tab_id).into()),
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
        let view = tab.command_view(&managed, wait_timeout, 0).await?;
        Ok((managed.id().to_owned(), view))
    }
    pub(in crate::session) async fn view(
        &self,
        id: &str,
        wait_timeout: Duration,
        skip: usize,
    ) -> Result<ViewResult> {
        if let Some(entry) = self.tab(id) {
            let store = Arc::clone(&self.store);
            return match entry {
                Entry::Live(handle) => handle.ready(id).await?.view(wait_timeout, skip).await,
                Entry::Remote(_) => Err(unknown_tab(id).into()),
                Entry::Stored(tab) => {
                    self.blocking
                        .run(move |_permit| {
                            Ok(TabSnapshot {
                                shell: tab.shell.clone(),
                                screen: tab.screen.read(&store, skip)?,
                            }
                            .into_view())
                        })
                        .await
                }
            };
        }
        let command = self.commands.get(id).map(|entry| entry.value().clone());
        match command {
            Some(Entry::Live((owner, managed))) => {
                owner.command_view(&managed, wait_timeout, skip).await
            }
            Some(Entry::Stored((tab_id, result))) => {
                let shell = match self.require_tab(&tab_id)? {
                    Entry::Live(tab) => {
                        tab.ready(&tab_id)
                            .await?
                            .with_operation(super::TabOperation::current_shell)
                            .await?
                    }
                    Entry::Stored(closed) => closed.shell.clone(),
                    Entry::Remote(_) => return Err(unknown_tab(&tab_id).into()),
                };
                let store = Arc::clone(&self.store);
                self.blocking
                    .run(move |_permit| result.snapshot.view(shell, result.reason, &store, skip))
                    .await
            }
            Some(Entry::Remote(_)) | None => {
                Err(RequestRejected::new(format!("unknown id {id}")).into())
            }
        }
    }
    pub(super) fn active_tabs(&self) -> Vec<Arc<Tab>> {
        self.tabs
            .iter()
            .filter_map(|entry| match entry.value().clone() {
                Entry::Live(handle) => handle.active(),
                Entry::Remote(_) | Entry::Stored(_) => None,
            })
            .collect()
    }
    async fn live_tab(&self, id: &str) -> Result<Arc<Tab>> {
        match self.require_tab(id)? {
            Entry::Live(handle) => handle.ready(id).await,
            Entry::Stored(_) => Err(closed_tab(id).into()),
            Entry::Remote(_) => Err(unknown_tab(id).into()),
        }
    }
    fn require_tab(&self, tab_id: &str) -> Result<TabEntry> {
        self.tab(tab_id).ok_or_else(|| unknown_tab(tab_id).into())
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
fn unknown_tab(tab_id: &str) -> RequestRejected {
    RequestRejected::new(format!(
        "Unknown Tab ID \"{tab_id}\", The ID does not exist, or the Tab has been reclaimed."
    ))
}
pub(super) fn closed_tab(id: &str) -> RequestRejected {
    RequestRejected::new(format!(
        "\"{id}\" exists in the records, but the tab has been closed. Did you run an exit command within it?"
    ))
}
impl Tab {
    pub(super) fn archive_tab(&self, snapshot: &TabSnapshot) -> Result<()> {
        if let Some(directory) = self.directory.upgrade() {
            let screen = self
                .store
                .writer()
                .snapshot(snapshot.screen.clone(), true)?;
            directory.tabs.insert(
                self.id().to_owned(),
                Entry::Stored(Arc::new(ArchivedTab {
                    shell: snapshot.shell.clone(),
                    screen,
                })),
            );
        }
        Ok(())
    }
    pub(in crate::session) fn archive_command(&self, id: &str, result: Arc<SettledCommand>) {
        if let Some(directory) = self.directory.upgrade()
            && let Some(mut entry) = directory.commands.get_mut(id)
        {
            *entry = Entry::Stored((self.id().to_owned(), result));
        }
    }
}
