use crate::runtime::protocol::{CommandOutput, OutputTokenizer, RichText};
use crate::session::command::records::CommandRecord;
use crate::terminal::{Sources, StreamDecoder};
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
    visible: RichText,
    tokens: usize,
    finished: bool,
}
impl SeparatedOutput {
    pub(super) fn new(sources: &Sources) -> Self {
        Self {
            stdout: StreamOutput::new(sources.clone()),
            stderr: StreamOutput::new(sources.clone()),
        }
    }
    pub(super) fn read(
        &mut self,
        record: &CommandRecord,
        tokenizer: &OutputTokenizer,
        finished: bool,
    ) -> Result<(CommandOutput, usize)> {
        self.stdout
            .refresh(&record.stdout, tokenizer, finished)
            .context("failed to read captured stdout")?;
        self.stderr
            .refresh(&record.stderr, tokenizer, finished)
            .context("failed to read captured stderr")?;
        let output = CommandOutput::Separated {
            stdout: self.stdout.visible.clone(),
            stderr: self.stderr.visible.clone(),
        };
        let tokens = self
            .stdout
            .tokens
            .checked_add(self.stderr.tokens)
            .context("combined output token count exceeds the supported range")?;
        Ok((output, tokens))
    }
}
impl StreamOutput {
    fn new(sources: Sources) -> Self {
        Self {
            offset: 0,
            parser: StreamDecoder::new(sources),
            visible: RichText::default(),
            tokens: 0,
            finished: false,
        }
    }
    fn refresh(&mut self, path: &Path, tokenizer: &OutputTokenizer, finished: bool) -> Result<()> {
        if self.finished {
            return Ok(());
        }
        let mut file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && self.offset == 0 => {
                self.finished = finished;
                return Ok(());
            }
            Err(error) => return Err(error.into()),
        };
        let end = file.metadata()?.len();
        let available = end
            .checked_sub(self.offset)
            .context("captured output was truncated")?;
        if available == 0 && !finished {
            return Ok(());
        }
        if available > 0 && self.offset != 0 {
            file.seek(SeekFrom::Start(self.offset))?;
        }
        let previous = self.visible.text.len();
        let mut text = String::from(core::mem::take(&mut self.visible.text));
        let read = self.read_appended(file, available, &mut text);
        if finished && read.is_ok() {
            self.parser
                .append(&[], true, &mut text, &mut self.visible.images);
            self.finished = true;
        }
        if text.len() != previous {
            self.tokens = tokenizer.count(&text);
        }
        self.visible.text = text.into();
        read
    }
    fn read_appended(&mut self, mut file: File, available: u64, text: &mut String) -> Result<()> {
        const CHUNK: usize = 64 * 1024;
        let mut remaining = usize::try_from(available)?;
        let mut buffer = vec![0; remaining.min(CHUNK)];
        while remaining > 0 {
            let length = remaining.min(CHUNK);
            let (bytes, _) = buffer.split_at_mut(length);
            file.read_exact(bytes)
                .context("captured output changed while being read")?;
            self.parser
                .append(bytes, false, text, &mut self.visible.images);
            self.offset += u64::try_from(length)?;
            remaining -= length;
        }
        Ok(())
    }
}
