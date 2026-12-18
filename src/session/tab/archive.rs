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
pub(super) struct Archive(Mutex<File>);
impl Archive {
    pub(super) fn new() -> Result<Self> {
        let file = tempfile::tempfile().context("failed to create temporary session history")?;
        Ok(Self(Mutex::new(file)))
    }
    pub(super) fn store(&self, record: &impl Serialize) -> Result<Position> {
        let data = rmp_serde::to_vec(record).context("failed to encode history record")?;
        let mut file = self.0.lock();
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
        let mut file = self.0.lock();
        file.seek(SeekFrom::Start(position.offset))?;
        file.read_exact(&mut data)
            .context("failed to read history record")?;
        drop(file);
        rmp_serde::from_slice(&data).context("failed to decode history record")
    }
}
