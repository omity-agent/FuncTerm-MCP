use super::{Hub, ManagedCommand, Phase, State, Submission};
use crate::foundation::contract::{CommandOutcome, CommandReport};
use crate::runtime::{bridge::Receipt, protocol::RequestRejected};
use crate::shell::{ShellChoice, frame::ShellRoute};
use crate::terminal::InputWindow;
use alloc::sync::Arc;
use anyhow::{Context as _, Result, ensure};
use std::path::PathBuf;
impl State {
    fn busy_id(&self) -> Option<&str> {
        self.foreground
            .as_ref()
            .map(|slot| slot.command.id())
            .or_else(|| self.continuation.as_ref().map(|record| record.id.as_str()))
    }
    pub(super) fn claimed(&self) -> Option<&str> {
        if let Some(record) = self.continuation.as_ref() {
            return (!record.released.is_cancelled()).then_some(record.id.as_str());
        }
        self.foreground
            .as_ref()
            .filter(|slot| matches!(slot.phase, Phase::Claimed))
            .map(|slot| slot.command.id())
    }
    pub(super) fn publish(&mut self, report: CommandReport) -> Result<String> {
        let slot = self
            .foreground
            .as_mut()
            .context("missing foreground command")?;
        ensure!(
            matches!(slot.phase, Phase::Claimed),
            "command is not claimed"
        );
        slot.phase = Phase::Reported(report);
        Ok(slot.command.record.fences.end(slot.command.id()))
    }
    fn target(&self, command: &ManagedCommand) -> Option<&Phase> {
        self.foreground
            .as_ref()
            .filter(|slot| core::ptr::eq(slot.command.as_ref(), command))
            .map(|slot| &slot.phase)
    }
}
impl Hub {
    pub(in crate::session) fn dispatch_route(&self, tab_id: &str) -> Result<ShellRoute> {
        let state = self.state.lock();
        if let Some(id) = state.busy_id() {
            return Err(RequestRejected::new(format!(
                "The command was not executed because `{tab_id}` is busy with `{id}`"
            ))
            .into());
        }
        Ok(state.route.clone())
    }
    pub(in crate::session) fn status(&self) -> (ShellRoute, bool) {
        let state = self.state.lock();
        (state.route.clone(), state.busy_id().is_none())
    }
    pub(in crate::session) fn submit(
        &self,
        route: &ShellRoute,
        command: Arc<ManagedCommand>,
        receipt: Receipt,
    ) -> Result<()> {
        let mut state = self.state.lock();
        ensure!(
            state.ready
                && state.route == *route
                && state.busy_id().is_none()
                && state.entering.is_none(),
            "shell is not ready for submission"
        );
        state.foreground = Some(Submission {
            command,
            phase: Phase::Pending(receipt),
        });
        drop(state);
        self.changed.notify(usize::MAX);
        Ok(())
    }
    pub(in crate::session) fn busy_command(&self) -> Option<Arc<ManagedCommand>> {
        self.state
            .lock()
            .foreground
            .as_ref()
            .map(|slot| Arc::clone(&slot.command))
    }
    pub(in crate::session) fn holds_command(&self, command: &ManagedCommand) -> bool {
        self.state.lock().target(command).is_some()
    }
    pub(in crate::session) fn release(&self, command: &ManagedCommand) -> Result<()> {
        let mut state = self.state.lock();
        ensure!(
            state.target(command).is_some(),
            "foreground command changed before settlement"
        );
        state.foreground = None;
        drop(state);
        Ok(())
    }
    pub(in crate::session) fn report(&self, command: &ManagedCommand) -> Option<CommandReport> {
        match *self.state.lock().target(command)? {
            Phase::Reported(report) => Some(report),
            Phase::Pending(_) | Phase::Claimed => None,
        }
    }
    pub(in crate::session) fn recover_at_prompt(
        &self,
        command: &ManagedCommand,
        cwd: String,
    ) -> Result<CommandReport> {
        let mut state = self.state.lock();
        match *state
            .target(command)
            .context("command is no longer current at prompt")?
        {
            Phase::Reported(report) => Ok(report),
            Phase::Claimed => {
                let report = CommandReport {
                    elapsed: None,
                    outcome: CommandOutcome::Returned {
                        exit_code: 130,
                        shell_exit: false,
                    },
                };
                state.publish(report)?;
                state.route.cwd = PathBuf::from(cwd);
                drop(state);
                Ok(report)
            }
            Phase::Pending(_) => anyhow::bail!("unclaimed command returned to prompt"),
        }
    }
    pub(in crate::session) fn input_target(
        &self,
        command: &ManagedCommand,
        window: InputWindow,
    ) -> Result<ShellChoice> {
        let state = self.state.lock();
        let valid = match (state.target(command), window) {
            (Some(&Phase::Claimed), InputWindow::Active) => state.route.frame == command.frame,
            (Some(&Phase::Reported(report)), InputWindow::Finished) => {
                report.outcome.exits_shell() && state.claimed().is_some()
            }
            _ => false,
        };
        if !valid {
            return Err(RequestRejected::new(
                "manual_write target command ended before input could be written",
            )
            .into());
        }
        Ok(state.route.frame.choice)
    }
}
