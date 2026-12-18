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
    CommandOutput, CommandSnapshot, EndReason, OutputTokenizer, OutputTokens, RequestRejected,
};
use crate::runtime::wait_until;
use crate::session::command::records::{CommandRecord, command_snapshot};
use crate::shell::frame::ShellFrame;
use crate::terminal::CommandCapture;
use alloc::sync::Arc;
use anyhow::{Result, ensure};
use core::time::Duration;
use std::sync::OnceLock;
use std::time::Instant;
use tokio::sync::Mutex;
pub(super) struct ManagedCommand {
    frame: ShellFrame,
    record: Arc<CommandRecord>,
    started_at: Instant,
    start_timeout: Duration,
    state: Mutex<ManagedCommandState>,
    outcome: OnceLock<Result<SettledCommand, String>>,
    capture: Arc<CommandCapture>,
    tokenizer: Arc<OutputTokenizer>,
}
struct ManagedCommandState {
    interrupted: bool,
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
        record: CommandRecord,
        capture: Arc<CommandCapture>,
        tokenizer: Arc<OutputTokenizer>,
        start_timeout: Duration,
    ) -> Self {
        tracing::debug!(command_id = %record.id, directory = %record.directory.display(), "command registered");
        Self {
            frame,
            record: Arc::new(record),
            started_at: Instant::now(),
            start_timeout,
            outcome: OnceLock::new(),
            state: Mutex::new(ManagedCommandState {
                interrupted: false,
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
    pub(super) fn deliver_input(&self, write: impl FnOnce() -> Result<bool>) -> Result<()> {
        let mut state = self.state.blocking_lock();
        if self.is_settled() || !self.capture.active() || self.record.report.get().is_some() {
            return Err(RequestRejected::new(
                "manual_write target command ended before input could be written",
            )
            .into());
        }
        state.interrupted |= write()?;
        drop(state);
        Ok(())
    }
    pub(super) async fn wait(&self, limit: Duration) -> Result<()> {
        wait_until(&self.record.settled, limit, || Ok(self.is_settled())).await?;
        Ok(())
    }
    fn is_settled(&self) -> bool {
        self.outcome.get().is_some()
    }
    pub(super) fn capture_finished(&self) -> Result<bool> {
        self.capture.finished()
    }
    async fn wait_for_start(&self) -> Result<()> {
        ensure!(
            self.capture.wait_started(self.start_timeout).await?,
            "shell did not start command within {:?}",
            self.start_timeout
        );
        Ok(())
    }
    async fn interrupted_prompt(&self) -> Result<Option<String>> {
        let mut revision = 0;
        while let Some((next, cwd)) = self.capture.wait_prompt(revision).await? {
            revision = next;
            if self.state.lock().await.interrupted {
                return Ok(Some(cwd));
            }
        }
        Ok(None)
    }
    fn time_consumption(&self) -> Duration {
        self.started_at.elapsed()
    }
    const fn registered_at(&self) -> Instant {
        self.started_at
    }
    fn snapshot(
        &self,
        state: &mut ManagedCommandState,
        title: String,
        report: Option<&CommandReport>,
        finished: bool,
    ) -> Result<CommandSnapshot> {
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
