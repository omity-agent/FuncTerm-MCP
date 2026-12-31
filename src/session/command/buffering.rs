use crate::runtime::protocol::{CommandOutput, OutputTokenizer, RichText};
use crate::session::command::records::CommandRecord;
use crate::terminal::{Sources, StreamDecoder};
use anyhow::{Context as _, Result, ensure};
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
        let bytes = self.read_appended(path)?;
        if bytes.is_empty() && !finished {
            return Ok(());
        }
        let previous = self.visible.text.len();
        self.parser.append(&bytes, finished, &mut self.visible);
        self.finished = finished;
        if self.visible.text.len() != previous {
            self.tokens = tokenizer.count(&self.visible.text);
        }
        Ok(())
    }
    fn read_appended(&mut self, path: &Path) -> Result<Vec<u8>> {
        let mut file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && self.offset == 0 => {
                return Ok(Vec::new());
            }
            Err(error) => return Err(error.into()),
        };
        let end = file.metadata()?.len();
        let available = end
            .checked_sub(self.offset)
            .context("captured output was truncated")?;
        if available == 0 {
            return Ok(Vec::new());
        }
        if self.offset != 0 {
            file.seek(SeekFrom::Start(self.offset))?;
        }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(usize::try_from(available)?)?;
        file.take(available).read_to_end(&mut bytes)?;
        ensure!(
            u64::try_from(bytes.len())? == available,
            "captured output changed while being read"
        );
        self.offset = end;
        Ok(bytes)
    }
}
