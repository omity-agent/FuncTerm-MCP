use super::{BlockingExecutor, TabSnapshot};
use alloc::sync::Arc;
use anyhow::{Context as _, Result};
use parking_lot::Mutex;
use serde::{Serialize, de::DeserializeOwned};
use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
#[derive(Clone, Copy)]
pub(super) struct Position {
    offset: u64,
    length: usize,
}
#[derive(Clone, Copy)]
pub(super) struct ArchivedTab {
    pub(super) shell: Position,
    screen: Position,
}
pub(super) struct Archive {
    file: Mutex<File>,
    blocking: BlockingExecutor,
}
impl Archive {
    pub(super) fn new(blocking: BlockingExecutor) -> Result<Self> {
        let file = tempfile::tempfile().context("failed to create temporary session history")?;
        Ok(Self {
            file: Mutex::new(file),
            blocking,
        })
    }
    pub(super) async fn read<T>(
        self: &Arc<Self>,
        read: impl FnOnce(&Self) -> Result<T> + Send + 'static,
    ) -> Result<T>
    where
        T: Send + 'static,
    {
        let archive = Arc::clone(self);
        self.blocking.run(move |_permit| read(&archive)).await
    }
    pub(super) fn store_tab(&self, snapshot: &TabSnapshot) -> Result<ArchivedTab> {
        Ok(ArchivedTab {
            shell: self.store(&snapshot.shell)?,
            screen: self.store(&snapshot.screen)?,
        })
    }
    pub(super) fn load_tab(&self, tab: ArchivedTab) -> Result<TabSnapshot> {
        Ok(TabSnapshot {
            shell: self.load(tab.shell)?,
            screen: self.load(tab.screen)?,
        })
    }
    pub(super) fn store(&self, record: &impl Serialize) -> Result<Position> {
        let data = rmp_serde::to_vec(record).context("failed to encode history record")?;
        let mut file = self.file.lock();
        let offset = file.seek(SeekFrom::End(0))?;
        file.write_all(&data)
            .context("failed to write history record")?;
        drop(file);
        Ok(Position {
            offset,
            length: data.len(),
        })
    }
    pub(super) fn load<T>(&self, position: Position) -> Result<T>
    where
        T: DeserializeOwned,
    {
        let mut data = vec![0; position.length];
        let mut file = self.file.lock();
        file.seek(SeekFrom::Start(position.offset))?;
        file.read_exact(&mut data)
            .context("failed to read history record")?;
        drop(file);
        rmp_serde::from_slice(&data).context("failed to decode history record")
    }
}
