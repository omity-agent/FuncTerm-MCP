use alloc::sync::Arc;
use anyhow::{Context as _, Result};
use parking_lot::{MappedMutexGuard, Mutex, MutexGuard};
use serde::{Serialize, de::DeserializeOwned};
use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};

#[derive(Clone, Copy)]
pub(super) struct Position {
    offset: u64,
    length: usize,
}
#[derive(Clone, Default)]
pub(super) struct Spool(Arc<Mutex<Option<File>>>);

impl Spool {
    fn file(&self) -> Result<MappedMutexGuard<'_, File>> {
        let mut slot = self.0.lock();
        if slot.is_none() {
            *slot =
                Some(tempfile::tempfile().context("failed to create temporary output storage")?);
        }
        Ok(MutexGuard::map(slot, |file| file.as_mut().unwrap()))
    }
    pub(super) fn append(&self, data: &[u8]) -> Result<Position> {
        let mut file = self.file()?;
        let offset = file.seek(SeekFrom::End(0))?;
        file.write_all(data).context("failed to store output")?;
        drop(file);
        Ok(Position {
            offset,
            length: data.len(),
        })
    }
    pub(super) fn store(&self, value: &impl Serialize) -> Result<Position> {
        self.append(&rmp_serde::to_vec(value)?)
    }
    pub(super) fn load<T>(&self, position: Position) -> Result<T>
    where
        T: DeserializeOwned,
    {
        let mut data = vec![0; position.length];
        let mut file = self.file()?;
        file.seek(SeekFrom::Start(position.offset))?;
        file.read_exact(&mut data)
            .context("failed to load output index")?;
        drop(file);
        Ok(rmp_serde::from_slice(&data)?)
    }
    pub(super) fn read_text(
        &self,
        position: Position,
        skip: usize,
        text: &mut String,
    ) -> Result<()> {
        let offset = position
            .offset
            .checked_add(u64::try_from(skip)?)
            .context("output offset overflow")?;
        let length = position
            .length
            .checked_sub(skip)
            .context("invalid token offset")?;
        let mut file = self.file()?;
        file.seek(SeekFrom::Start(offset))?;
        let read = (&mut *file)
            .take(u64::try_from(length)?)
            .read_to_string(text)?;
        drop(file);
        anyhow::ensure!(read == length, "incomplete output block");
        Ok(())
    }
}
