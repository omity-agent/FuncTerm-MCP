use super::{ManagedCommand, SessionEnd, SettledCommand};
use crate::foundation::contract::{CommandOutcome, CommandReport};
use crate::runtime::protocol::{CommandSnapshot, EndReason};
use crate::session::command::records::command_note;
use anyhow::{Result, ensure};
use std::path::PathBuf;
#[derive(Clone, Copy)]
pub(super) enum Completion<'report> {
    Reported(&'report CommandReport),
    Ended(SessionEnd),
}
impl ManagedCommand {
    pub(super) fn interruption_report(&self, cwd: String) -> Result<CommandReport> {
        ensure!(
            self.state.blocking_lock().interrupted,
            "shell returned to its prompt without publishing command completion"
        );
        Ok(CommandReport {
            command_id: self.id().to_owned(),
            elapsed: None,
            cwd,
            outcome: CommandOutcome::Returned {
                exit_code: 130,
                shell_exit: false,
            },
        })
    }
    pub(in crate::session) fn view(&self) -> Result<(EndReason, CommandSnapshot)> {
        let mut state = self.state.blocking_lock();
        if let Some(outcome) = self.outcome.get() {
            let result = outcome
                .as_ref()
                .map_err(|message| anyhow::anyhow!("{message}"))?;
            return Ok((result.reason, result.view.clone()));
        }
        let snapshot = self.snapshot(&mut state, self.capture.title(), None, false)?;
        drop(state);
        Ok((EndReason::WaitTimeout, snapshot))
    }
    pub(super) fn settle(
        &self,
        tab: &super::super::tab::Tab,
        completion: Completion<'_>,
        update_cwd: impl FnOnce(PathBuf),
    ) -> Result<()> {
        let mut state = self.state.blocking_lock();
        if self.is_settled() {
            return Ok(());
        }
        let title = if matches!(completion, Completion::Reported(_)) {
            self.capture.title()
        } else {
            self.capture.cancel()?
        };
        let report = match completion {
            Completion::Reported(report) => Some(report),
            Completion::Ended(SessionEnd::Failed) => None,
            Completion::Ended(SessionEnd::Exited(_) | SessionEnd::Closed) => {
                self.record.report.get()
            }
        };
        let mut view = self.snapshot(&mut state, title, report, true)?;
        let reason = if let Some(result) = report {
            update_cwd(PathBuf::from(&result.cwd));
            EndReason::CommandEnded
        } else if let Completion::Ended(SessionEnd::Exited(exit_code)) = completion {
            view.command.exit_code = Some(exit_code);
            EndReason::CommandEnded
        } else {
            view.command.exit_code = Some(1_i32);
            let (reason, note) = if matches!(completion, Completion::Ended(SessionEnd::Closed)) {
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
        if state.interrupted
            && matches!(reason, EndReason::CommandEnded)
            && view.command.exit_code.is_some_and(|code| code != 0_i32)
        {
            view.command.exit_code = Some(130_i32);
        }
        view.command.finished = true;
        let settled = self
            .outcome
            .get_or_init(|| Ok(SettledCommand { reason, view }));
        drop(state);
        self.record.settled.notify(usize::MAX);
        if let Ok(result) = settled.as_ref() {
            tab.archive_command(self.id(), reason, &result.view);
        }
        Ok(())
    }
    pub(super) fn mark_unavailable(&self, error: &anyhow::Error) {
        if self.outcome.set(Err(format!("{error:#}"))).is_ok() {
            self.record.settled.notify(usize::MAX);
        }
    }
}
