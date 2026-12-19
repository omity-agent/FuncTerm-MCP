use super::{ManagedCommand, SessionEnd, SettledCommand};
use crate::foundation::contract::CommandReport;
use crate::runtime::protocol::{CommandSnapshot, EndReason};
use crate::session::command::records::command_note;
use anyhow::Result;
#[derive(Clone, Copy)]
pub(super) enum Completion {
    Reported(CommandReport),
    Ended(SessionEnd, Option<CommandReport>),
}
impl ManagedCommand {
    pub(in crate::session) fn view(&self) -> Result<(EndReason, CommandSnapshot)> {
        if let Some(outcome) = self.outcome.get() {
            let result = outcome
                .as_ref()
                .map_err(|message| anyhow::anyhow!("{message}"))?;
            return Ok((result.reason, result.view.clone()));
        }
        let snapshot = self.snapshot(self.capture.title(), None, false)?;
        Ok((EndReason::WaitTimeout, snapshot))
    }
    pub(super) fn settle(
        &self,
        tab: &super::super::tab::Tab,
        completion: Completion,
    ) -> Result<()> {
        if self.is_settled() {
            return Ok(());
        }
        let (title, report) = match completion {
            Completion::Reported(report) => (self.capture.title(), Some(report)),
            Completion::Ended(_, report) => (self.capture.cancel()?, report),
        };
        let mut view = self.snapshot(title, report.as_ref(), true)?;
        let reason = if report.is_some() {
            EndReason::CommandEnded
        } else if let Completion::Ended(SessionEnd::Exited(exit_code), _) = completion {
            view.command.exit_code = Some(exit_code);
            EndReason::CommandEnded
        } else {
            view.command.exit_code = Some(1_i32);
            let (reason, note) = if matches!(completion, Completion::Ended(SessionEnd::Closed, _)) {
                (EndReason::TabClosed, "Tab was closed")
            } else {
                (
                    EndReason::CommandFailed,
                    "FuncTerm could not complete the command",
                )
            };
            view.note = command_note(&view.command.output, note);
            reason
        };
        if self.capture.interrupted()
            && matches!(reason, EndReason::CommandEnded)
            && view.command.exit_code.is_some_and(|code| code != 0_i32)
        {
            view.command.exit_code = Some(130_i32);
        }
        view.command.finished = true;
        let settled = self
            .outcome
            .get_or_init(|| Ok(SettledCommand { reason, view }));
        self.settled.notify(usize::MAX);
        if let Ok(result) = settled.as_ref() {
            tab.archive_command(self.id(), reason, &result.view);
        }
        Ok(())
    }
    pub(super) fn mark_unavailable(&self, error: &anyhow::Error) {
        if self.outcome.set(Err(format!("{error:#}"))).is_ok() {
            self.settled.notify(usize::MAX);
        }
    }
}
