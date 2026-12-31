mod completion;
mod delivery;
pub(super) mod records;
mod settlement;
mod supervision;
pub(super) use settlement::SessionEnd;
mod buffering;
use self::buffering::SeparatedOutput;
use crate::foundation::contract::CommandReport;
use crate::runtime::protocol::{
    CommandOutput, CommandSnapshot, EndReason, OutputTokenizer, OutputTokens,
};
use crate::session::command::records::{CommandRecord, command_snapshot};
use crate::shell::frame::ShellFrame;
use crate::terminal::CommandCapture;
use alloc::sync::Arc;
use anyhow::{Result, ensure};
use core::time::Duration;
use parking_lot::Mutex;
use std::sync::OnceLock;
use std::time::Instant;
use tokio_util::sync::CancellationToken;
pub(super) struct ManagedCommand {
    pub(super) frame: ShellFrame,
    pub(super) record: Arc<CommandRecord>,
    pub(super) settled: CancellationToken,
    started_at: Instant,
    start_timeout: Duration,
    output: Mutex<OutputState>,
    outcome: OnceLock<Result<SettledCommand, String>>,
    pub(super) capture: Arc<CommandCapture>,
    tokenizer: Arc<OutputTokenizer>,
}
struct OutputState {
    separated: Option<SeparatedOutput>,
    terminal_tokens: OutputTokens,
}
struct SettledCommand {
    reason: EndReason,
    view: CommandSnapshot,
}
impl ManagedCommand {
    fn new(
        frame: ShellFrame,
        record: Arc<CommandRecord>,
        capture: Arc<CommandCapture>,
        tokenizer: Arc<OutputTokenizer>,
        start_timeout: Duration,
    ) -> Self {
        tracing::debug!(command_id = %record.id, directory = %record.directory.display(), "command registered");
        Self {
            frame,
            record,
            settled: CancellationToken::new(),
            started_at: Instant::now(),
            start_timeout,
            outcome: OnceLock::new(),
            output: Mutex::new(OutputState {
                separated: None,
                terminal_tokens: OutputTokens::default(),
            }),
            capture,
            tokenizer,
        }
    }
    pub(super) fn id(&self) -> &str {
        &self.record.id
    }
    pub(super) async fn wait(&self, limit: Duration) {
        if !limit.is_zero() && !self.is_settled() {
            tokio::select! {
                () = self.settled.cancelled() => {}
                () = tokio::time::sleep(limit) => {}
            }
        }
    }
    fn is_settled(&self) -> bool {
        self.outcome.get().is_some()
    }
    async fn wait_for_start(&self) -> Result<()> {
        ensure!(
            self.capture.wait_started(self.start_timeout).await?,
            "shell did not start command within {:?}",
            self.start_timeout
        );
        Ok(())
    }
    fn time_consumption(&self) -> Duration {
        self.started_at.elapsed()
    }
    const fn registered_at(&self) -> Instant {
        self.started_at
    }
    fn snapshot(
        &self,
        title: String,
        report: Option<&CommandReport>,
        finished: bool,
    ) -> Result<CommandSnapshot> {
        let mut state = self.output.lock();
        let (output, tokens) = if let Some(output) = self.capture.output()? {
            let count = state.terminal_tokens.count(&self.tokenizer, &output.text);
            let captured = CommandOutput::Terminal { output };
            (captured, count)
        } else {
            state
                .separated
                .get_or_insert_with(|| SeparatedOutput::new(&self.capture.sources))
                .read(&self.record, &self.tokenizer, finished)?
        };
        drop(state);
        let elapsed = if finished {
            self.capture
                .elapsed()
                .unwrap_or_else(|| self.time_consumption())
        } else {
            self.time_consumption()
        };
        Ok(command_snapshot(elapsed, title, output, tokens, report))
    }
}
