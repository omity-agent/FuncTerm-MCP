use crate::foundation::contract::CommandReport;
use crate::output::{OutputRef, OutputStore};
use crate::runtime::protocol::{
    CommandOutput, CommandView, EndReason, RequestRejected, ShellView, ViewResult,
};
use anyhow::{Context as _, Result};
use core::time::Duration;

pub(super) enum Captured {
    Terminal(OutputRef),
    Separated {
        stdout: OutputRef,
        stderr: OutputRef,
    },
}
pub(in crate::session) struct CommandSnapshot {
    title: String,
    output: Captured,
    tokens: usize,
    pub(super) exit_code: Option<i32>,
    time_consumption: Duration,
    pub(super) finished: bool,
    pub(super) note: String,
}
impl CommandSnapshot {
    pub(super) fn new(
        observed: Duration,
        title: String,
        output: Captured,
        report: Option<&CommandReport>,
    ) -> Result<Self> {
        #[expect(
            clippy::pattern_type_mismatch,
            reason = "borrow the stream indexes before moving them into the snapshot"
        )]
        let (tokens, empty) = match &output {
            Captured::Terminal(stream) => (stream.tokens, "No terminal output was captured."),
            Captured::Separated { stdout, stderr } => (
                stdout
                    .tokens
                    .checked_add(stderr.tokens)
                    .context("combined output token count overflow")?,
                "No stdout or stderr content was captured.",
            ),
        };
        Ok(Self {
            title,
            output,
            tokens,
            exit_code: report.map(|result| result.outcome.exit_code()),
            time_consumption: report.map_or(observed, |result| result.elapsed.unwrap_or(observed)),
            finished: report.is_some(),
            note: if tokens == 0 {
                empty.to_owned()
            } else {
                String::new()
            },
        })
    }
    pub(in crate::session) fn view(
        &self,
        mut shell: ShellView,
        end_reason: EndReason,
        store: &OutputStore,
        skip: usize,
    ) -> Result<ViewResult> {
        #[expect(
            clippy::pattern_type_mismatch,
            reason = "read through borrowed stream indexes"
        )]
        let output = match &self.output {
            Captured::Terminal(stream) => CommandOutput::Terminal {
                output: stream.read(store, skip)?,
            },
            Captured::Separated { stdout, stderr } => {
                if skip != 0 {
                    return Err(RequestRejected::new(
                        "start_token must be 1 for separated stdout/stderr output",
                    )
                    .into());
                }
                CommandOutput::Separated {
                    stdout: stdout.read(store, 0)?,
                    stderr: stderr.read(store, 0)?,
                }
            }
        };
        shell.title.clone_from(&self.title);
        Ok(ViewResult::Command {
            shell,
            command: CommandView {
                output,
                total_output_tokens: self.tokens,
                exit_code: self.exit_code,
                time_consumption: self.time_consumption,
                finished: self.finished,
            },
            note: self.note.clone(),
            end_reason,
        })
    }
}
