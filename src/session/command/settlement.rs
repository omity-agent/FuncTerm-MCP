use super::super::{
    pty::ShellSession,
    tab::{Tab, TabOperation},
};
use super::{ManagedCommand, RuntimeFailure, completion::Completion};
use crate::foundation::contract::CommandReport;
use crate::session::control::Hub;
use crate::terminal::{ShellPrompt, Terminal};
use alloc::sync::Arc;
use anyhow::Result;
#[derive(Clone, Copy)]
pub(in crate::session) enum SessionEnd {
    Closed,
    Exited(i32),
    Failed(RuntimeFailure),
}
pub(super) async fn wait_for_resumption(
    command: &ManagedCommand,
    terminal: &Terminal,
    hub: &Hub,
) -> Result<Option<Arc<ShellPrompt>>> {
    let published = crate::runtime::wait_for(&hub.changed, || {
        Ok(hub.resumed(command.frame).then_some(()))
    });
    tokio::select! {
        biased;
        ready = published => {
            ready?;
            Ok(None)
        }
        prompted = parent_prompt(command, terminal, hub) => prompted.map(Some),
    }
}
async fn parent_prompt(
    command: &ManagedCommand,
    terminal: &Terminal,
    hub: &Hub,
) -> Result<Arc<ShellPrompt>> {
    let mut after = command.registered_at();
    loop {
        let prompt = terminal.wait_for_prompt_after(after).await?;
        after = prompt.observed_at;
        if hub.awaiting_prompt(command.frame, prompt.frame_id) {
            return Ok(prompt);
        }
    }
}
impl TabOperation {
    pub(in crate::session) fn end_session(
        &mut self,
        session: &ShellSession,
        end: SessionEnd,
    ) -> Result<()> {
        self.release_capacity();
        if let Err(error) = session.terminate() {
            if let Some(command) = session.control.hub.busy_command() {
                command.mark_unavailable(&error);
            }
            return Err(error);
        }
        let settlement = session
            .control
            .hub
            .busy_command()
            .map_or(Ok(()), |command| {
                self.settle_closing(session, &command, end)
            });
        let recorded = self.record_closure(session);
        settlement.and(recorded)
    }
    fn settle_closing(
        &self,
        session: &ShellSession,
        command: &ManagedCommand,
        end: SessionEnd,
    ) -> Result<()> {
        let hub = &session.control.hub;
        let report = match end {
            SessionEnd::Failed(_) => None,
            SessionEnd::Exited(_) | SessionEnd::Closed => hub.report(command),
        };
        let settled = command.settle(self, Completion::Ended(end, report));
        if let Err(error) = settled.as_ref() {
            command.mark_unavailable(error);
        }
        let released = hub.release(command);
        settled.and(released)
    }
    pub(super) fn settle_reported(
        &mut self,
        session: &ShellSession,
        command: &ManagedCommand,
        report: CommandReport,
    ) -> Result<()> {
        command.settle(self, Completion::Reported(report))?;
        session.control.hub.release(command)?;
        if report.outcome.exits_shell() && command.frame.is_root() {
            self.end_session(session, SessionEnd::Closed)?;
        }
        Ok(())
    }
}
impl Tab {
    pub(in crate::session) async fn stop_after_failure(
        self: &Arc<Self>,
        command: Arc<ManagedCommand>,
        fault: RuntimeFailure,
    ) -> Result<()> {
        self.with_operation(move |tab| {
            if let Some(session) = tab.active_session()?
                && session.control.hub.holds_command(&command)
            {
                tab.end_session(&session, SessionEnd::Failed(fault))?;
            }
            Ok(())
        })
        .await
    }
}
