use super::records::CommandRecord;
use super::snapshot::Captured;
use crate::output::{OutputRef, OutputStore, OutputWriter};
use crate::runtime::protocol::RichText;
use crate::terminal::{Sources, StreamDecoder};
use alloc::sync::Arc;
use anyhow::{Context as _, Result};
use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::Path;

pub(super) struct SeparatedOutput {
    stdout: StreamOutput,
    stderr: StreamOutput,
}
struct StreamOutput {
    offset: u64,
    parser: StreamDecoder,
    writer: OutputWriter,
    cached: Option<OutputRef>,
    finished: bool,
}
impl SeparatedOutput {
    pub(super) fn new(sources: &Sources, store: &Arc<OutputStore>) -> Self {
        Self {
            stdout: StreamOutput::new(sources.clone(), store.writer()),
            stderr: StreamOutput::new(sources.clone(), store.writer()),
        }
    }
    pub(super) fn read(&mut self, record: &CommandRecord, finished: bool) -> Result<Captured> {
        Ok(Captured::Separated {
            stdout: self
                .stdout
                .read(&record.stdout, finished)
                .context("failed to read captured stdout")?,
            stderr: self
                .stderr
                .read(&record.stderr, finished)
                .context("failed to read captured stderr")?,
        })
    }
}
impl StreamOutput {
    fn new(sources: Sources, writer: OutputWriter) -> Self {
        Self {
            offset: 0,
            parser: StreamDecoder::new(sources),
            writer,
            cached: None,
            finished: false,
        }
    }
    fn read(&mut self, path: &Path, finished: bool) -> Result<OutputRef> {
        if !self.finished {
            match File::open(path) {
                Ok(file) => self.refresh(file)?,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound && self.offset == 0 => {}
                Err(error) => return Err(error.into()),
            }
            if finished {
                self.decode(&[], true)?;
                self.finished = true;
            }
        }
        if let Some(output) = self.cached.as_ref() {
            return Ok(output.clone());
        }
        let output = self.writer.snapshot(RichText::default(), self.finished)?;
        self.cached = Some(output.clone());
        Ok(output)
    }
    fn refresh(&mut self, mut file: File) -> Result<()> {
        const CHUNK: usize = 64 * 1024;
        let available = file
            .metadata()?
            .len()
            .checked_sub(self.offset)
            .context("captured output was truncated")?;
        if available == 0 {
            return Ok(());
        }
        if self.offset != 0 {
            file.seek(SeekFrom::Start(self.offset))?;
        }
        let mut remaining = usize::try_from(available)?;
        let mut buffer = vec![0; remaining.min(CHUNK)];
        while remaining > 0 {
            let length = remaining.min(CHUNK);
            let (bytes, _) = buffer.split_at_mut(length);
            file.read_exact(bytes)
                .context("captured output changed while being read")?;
            self.decode(bytes, false)?;
            self.offset += u64::try_from(length)?;
            remaining -= length;
        }
        Ok(())
    }
    fn decode(&mut self, bytes: &[u8], finished: bool) -> Result<()> {
        self.cached = None;
        let mut text = String::with_capacity(bytes.len());
        let mut images = Vec::new();
        self.parser.append(bytes, finished, &mut text, &mut images);
        self.writer.append(&text, images)
    }
}
