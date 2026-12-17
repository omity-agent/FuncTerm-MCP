mod buffering;
mod history;
use self::{buffering::SeparatedOutput, history::CommandInputHistory};
use crate::foundation::contract::CommandReport;
use crate::runtime::protocol::{
    CommandOutput, CommandSnapshot, EndReason, OutputTokenizer, OutputTokens, RequestRejected,
};
use crate::runtime::session::keyboard::InputDelivery;
use crate::runtime::session::observation::wait_until;
use crate::runtime::session::records::{CommandRecord, command_snapshot};
use crate::runtime::session::terminal::CommandCapture;
use crate::shell::frame::ShellFrame;
use alloc::sync::Arc;
use anyhow::{Result, ensure};
use core::time::Duration;
use event_listener::Event;
use std::sync::OnceLock;
use std::time::Instant;
use tokio::sync::Mutex;
pub(in crate::engine::runtime::session::manager) struct ManagedCommand {
    id: String,
    pub(super) frame: ShellFrame,
    pub(super) record: Arc<CommandRecord>,
    started_at: Instant,
    start_timeout: Duration,
    pub(super) state: Mutex<ManagedCommandState>,
    pub(super) outcome: OnceLock<Result<SettledCommand, String>>,
    pub(super) capture: Arc<CommandCapture>,
    pub(super) tokenizer: Arc<OutputTokenizer>,
    pub(super) settled: Event,
}
pub(super) struct ManagedCommandState {
    pub(super) input: CommandInputHistory,
    separated: Option<SeparatedOutput>,
    terminal_tokens: OutputTokens,
}
pub(super) struct SettledCommand {
    pub(super) reason: EndReason,
    pub(super) view: CommandSnapshot,
}
impl ManagedCommand {
    pub(super) fn new(
        id: String,
        frame: ShellFrame,
        record: CommandRecord,
        capture: Arc<CommandCapture>,
        tokenizer: Arc<OutputTokenizer>,
        start_timeout: Duration,
    ) -> Self {
        tracing :: debug ! (command_id = % id , directory = % record . directory . display () , "command registered");
        Self {
            id,
            frame,
            record: Arc::new(record),
            started_at: Instant::now(),
            start_timeout,
            outcome: OnceLock::new(),
            state: Mutex::new(ManagedCommandState {
                input: CommandInputHistory::default(),
                separated: None,
                terminal_tokens: OutputTokens::default(),
            }),
            capture,
            tokenizer,
            settled: Event::new(),
        }
    }
    pub(in crate::engine::runtime::session::manager) fn id(&self) -> &str {
        &self.id
    }
    pub(super) fn record(&self) -> &CommandRecord {
        &self.record
    }
    pub(in crate::engine::runtime::session::manager) fn deliver_input(
        &self,
        write: impl FnOnce() -> Result<InputDelivery>,
    ) -> Result<()> {
        let mut state = self.state.blocking_lock();
        if self.is_settled()
            || !self.capture.active()
            || CommandReport::exists(&self.record.directory)?
        {
            return Err(RequestRejected::new(
                "manual_write target command ended before input could be written",
            )
            .into());
        }
        let delivery = write()?;
        state.input.observe(delivery);
        drop(state);
        Ok(())
    }
    pub(in crate::engine::runtime::session::manager) async fn wait(
        &self,
        limit: Duration,
    ) -> Result<()> {
        wait_until(&self.settled, limit, || Ok(self.is_settled())).await?;
        Ok(())
    }
    pub(super) fn is_settled(&self) -> bool {
        self.outcome.get().is_some()
    }
    pub(in crate::engine::runtime::session::manager) fn capture_finished(&self) -> Result<bool> {
        self.capture.finished()
    }
    pub(super) async fn wait_for_start(&self) -> Result<()> {
        ensure!(
            self.capture.wait_started(self.start_timeout).await?,
            "shell did not start command within {:?}",
            self.start_timeout
        );
        Ok(())
    }
    pub(super) async fn interrupted_prompt(&self) -> Result<Option<String>> {
        let mut revision = 0;
        while let Some((next, cwd)) = self.capture.wait_prompt(revision).await? {
            revision = next;
            if self.state.lock().await.input.interrupted() {
                return Ok(Some(cwd));
            }
        }
        Ok(None)
    }
    pub(super) fn time_consumption(&self) -> Duration {
        self.started_at.elapsed()
    }
    pub(super) const fn registered_at(&self) -> Instant {
        self.started_at
    }
    pub(super) fn snapshot(
        &self,
        state: &mut ManagedCommandState,
        title: String,
        report: Option<&CommandReport<String>>,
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
