mod completion;
mod delivery;
pub(super) mod records;
mod settlement;
mod supervision;
pub(super) use settlement::SessionEnd;
mod buffering;
use self::buffering::SeparatedOutput;
use crate::foundation::contract::CommandReport;
mod snapshot;
use self::snapshot::{Captured, CommandSnapshot};
use crate::output::OutputStore;
use crate::runtime::protocol::{EndReason, RuntimeFailure};
use crate::session::command::records::CommandRecord;
use crate::shell::frame::ShellFrame;
use crate::terminal::CommandCapture;
use alloc::sync::Arc;
use anyhow::{Context as _, Result, ensure};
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
    separated: Mutex<Option<SeparatedOutput>>,
    outcome: OnceLock<Result<Arc<SettledCommand>, RuntimeFailure>>,
    pub(super) capture: Arc<CommandCapture>,
    store: Arc<OutputStore>,
}
pub(super) struct SettledCommand {
    pub(super) reason: EndReason,
    pub(super) snapshot: CommandSnapshot,
}
impl ManagedCommand {
    fn new(
        frame: ShellFrame,
        record: Arc<CommandRecord>,
        capture: Arc<CommandCapture>,
        store: Arc<OutputStore>,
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
            separated: Mutex::default(),
            capture,
            store,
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
            self.capture
                .wait_started(self.start_timeout)
                .await
                .context(RuntimeFailure::Capture)?,
            RuntimeFailure::CommandTimeout(self.start_timeout)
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
        let output = if let Some(output) = self.capture.output()? {
            Captured::Terminal(output)
        } else {
            self.separated
                .lock()
                .get_or_insert_with(|| SeparatedOutput::new(&self.capture.sources, &self.store))
                .read(&self.record, finished)?
        };
        let elapsed = if finished {
            self.capture
                .elapsed()
                .unwrap_or_else(|| self.time_consumption())
        } else {
            self.time_consumption()
        };
        CommandSnapshot::new(elapsed, title, output, report)
    }
}
