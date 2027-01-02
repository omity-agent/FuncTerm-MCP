use super::{ManagedCommand, SessionEnd, SettledCommand};
use crate::foundation::contract::CommandReport;
use crate::runtime::protocol::EndReason;
use alloc::sync::Arc;
use anyhow::Result;
#[derive(Clone, Copy)]
pub(super) enum Completion {
    Reported(CommandReport),
    Ended(SessionEnd, Option<CommandReport>),
}
impl ManagedCommand {
    pub(in crate::session) fn view(&self) -> Result<Arc<SettledCommand>> {
        if let Some(outcome) = self.outcome.get() {
            return outcome
                .clone()
                .map_err(|message| anyhow::anyhow!("{message}"));
        }
        Ok(Arc::new(SettledCommand {
            reason: EndReason::WaitTimeout,
            snapshot: self.snapshot(self.capture.title(), None, false)?,
        }))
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
            Completion::Ended(_, report) => (self.capture.finish(None)?, report),
        };
        let mut view = self.snapshot(title, report.as_ref(), true)?;
        let reason = if report.is_some() {
            EndReason::CommandEnded
        } else if let Completion::Ended(SessionEnd::Exited(exit_code), _) = completion {
            view.exit_code = Some(exit_code);
            EndReason::CommandEnded
        } else {
            view.exit_code = Some(1_i32);
            let (reason, note) = if matches!(completion, Completion::Ended(SessionEnd::Closed, _)) {
                (EndReason::TabClosed, "Tab was closed")
            } else {
                (
                    EndReason::CommandFailed,
                    "FuncTerm could not complete the command",
                )
            };
            if !view.note.is_empty() {
                view.note.insert(0, '\n');
            }
            view.note.insert_str(0, note);
            reason
        };
        view.finished = true;
        let settled = self.outcome.get_or_init(|| {
            Ok(Arc::new(SettledCommand {
                reason,
                snapshot: view,
            }))
        });
        self.settled.cancel();
        if let Ok(result) = settled.as_ref() {
            tab.archive_command(self.id(), Arc::clone(result));
        }
        Ok(())
    }
    pub(super) fn mark_unavailable(&self, error: &anyhow::Error) {
        if self.outcome.set(Err(format!("{error:#}"))).is_ok() {
            self.settled.cancel();
        }
    }
}
