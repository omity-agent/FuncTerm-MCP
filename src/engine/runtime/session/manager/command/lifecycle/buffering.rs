use crate::runtime::protocol::{CommandOutput, OutputTokenizer, RichText};
use crate::runtime::session::records::CommandRecord;
use crate::runtime::session::terminal::{Sources, StreamDecoder};
use anyhow::{Context as _, Result, bail, ensure};
use encoding_rs::{CoderResult, Decoder};
use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::Path;
pub(super) struct SeparatedOutput {
    stdout: StreamOutput,
    stderr: StreamOutput,
}
struct StreamOutput {
    offset: u64,
    decoder: Decoder,
    parser: StreamDecoder,
    visible: RichText,
    tokens: usize,
    finished: bool,
    failure: Option<String>,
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
            decoder: encoding_rs::UTF_8.new_decoder(),
            parser: StreamDecoder::new(sources),
            visible: RichText::default(),
            tokens: 0,
            finished: false,
            failure: None,
        }
    }
    fn refresh(&mut self, path: &Path, tokenizer: &OutputTokenizer, finished: bool) -> Result<()> {
        if let Some(message) = self.failure.as_deref() {
            bail!("{message}");
        }
        if self.finished {
            return Ok(());
        }
        let bytes = self.read_appended(path)?;
        if bytes.is_empty() && !finished {
            return Ok(());
        }
        let decoded = self.decode(&bytes, finished).inspect_err(|error| {
            self.failure = Some(format!("{error:#}"));
        })?;
        self.finished = finished;
        if !decoded.is_empty() {
            let previous = self.visible.text.len();
            self.parser.append(&decoded, &mut self.visible);
            if self.visible.text.len() != previous {
                self.tokens = tokenizer.count(&self.visible.text);
            }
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
        let available = file
            .metadata()?
            .len()
            .checked_sub(self.offset)
            .context("captured output was truncated")?;
        if available == 0 {
            return Ok(Vec::new());
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut bytes = Vec::new();
        file.take(available).read_to_end(&mut bytes)?;
        let consumed = u64::try_from(bytes.len())?;
        ensure!(
            consumed == available,
            "captured output changed while being read"
        );
        self.offset = self
            .offset
            .checked_add(consumed)
            .context("captured output position overflowed")?;
        Ok(bytes)
    }
    fn decode(&mut self, bytes: &[u8], finished: bool) -> Result<String> {
        let capacity = self
            .decoder
            .max_utf8_buffer_length(bytes.len())
            .context("decoded output exceeds the supported size")?;
        let mut decoded = String::new();
        decoded
            .try_reserve(capacity)
            .context("failed to reserve decoded output storage")?;
        let (result, consumed, _replaced) =
            self.decoder.decode_to_string(bytes, &mut decoded, finished);
        match result {
            CoderResult::InputEmpty => ensure!(
                consumed == bytes.len(),
                "output decoder did not consume the captured bytes"
            ),
            CoderResult::OutputFull => bail!("output decoder exceeded its reserved storage"),
        }
        Ok(decoded)
    }
}
