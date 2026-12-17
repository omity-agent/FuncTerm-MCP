use super::{CommandOutput, RequestRejected, ViewResult};
use anyhow::{Context as _, Result};
use bytestring::ByteString;
use core::num::NonZeroUsize;
pub(crate) struct OutputTokenizer {
    tokenizer: toktok::Tokenizer,
}
#[derive(Default)]
pub(crate) struct OutputTokens {
    text: ByteString,
    tokens: usize,
}
impl OutputTokens {
    pub(crate) fn count(&mut self, tokenizer: &OutputTokenizer, text: &ByteString) -> usize {
        if self.text != *text {
            self.tokens = tokenizer.count(text);
            self.text = text.clone();
        }
        self.tokens
    }
}
impl OutputTokenizer {
    pub(crate) fn new(encoding: &str) -> Result<Self> {
        Ok(Self {
            tokenizer: toktok::Tokenizer::builtin(encoding)
                .with_context(|| format!("failed to initialize output tokenizer {encoding}"))?,
        })
    }
    pub(crate) fn count(&self, text: &str) -> usize {
        self.tokenizer.count(text.as_bytes())
    }
    pub(crate) fn start_at(
        &self,
        mut view: ViewResult,
        start_token: NonZeroUsize,
    ) -> Result<ViewResult> {
        #[expect(
            clippy::pattern_type_mismatch,
            reason = "slice the selected output in place"
        )]
        let stream = match &mut view {
            ViewResult::Tab {
                screen,
                shell: _,
                note: _,
            } => screen,
            ViewResult::Command {
                command,
                shell: _,
                note: _,
                end_reason: _,
            } => match &mut command.output {
                CommandOutput::Terminal { output } => output,
                CommandOutput::Separated {
                    stdout: _,
                    stderr: _,
                } => {
                    return Err(RequestRejected::new(
                        "start_token must be 1 for separated stdout/stderr output",
                    )
                    .into());
                }
            },
        };
        let prefix = self
            .tokenizer
            .truncate(stream.text.as_bytes(), start_token.get() - 1);
        stream.skip(prefix.bytes)?;
        Ok(view)
    }
}
