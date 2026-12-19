use super::{CommandRecord, Hub, Phase, State};
use alloc::sync::Arc;
pub(super) struct Parent {
    route: crate::shell::frame::ShellRoute,
    continuation: Option<Arc<CommandRecord>>,
}
use crate::foundation::contract::{CommandOutcome, CommandReport};
use crate::shell::frame::ShellFrame;
use anyhow::{Context as _, Result, ensure};
use std::path::PathBuf;
use std::time::Instant;
pub(super) struct Activation {
    route: crate::shell::frame::ShellRoute,
    started: Instant,
}
impl State {
    pub(super) fn enter(
        &mut self,
        child: ShellFrame,
        cwd: PathBuf,
        command: Option<&str>,
    ) -> Result<String> {
        ensure!(
            !child.is_root()
                && self.entering.is_none()
                && child.id() != self.route.frame.id()
                && !self
                    .parents
                    .iter()
                    .any(|parent| parent.route.frame.id() == child.id()),
            "invalid nested shell frame"
        );
        ensure!(
            self.claimed() == command,
            "nested shell does not belong to current command"
        );
        self.entering = Some(Activation {
            route: child.route(cwd),
            started: Instant::now(),
        });
        Ok(String::new())
    }
    pub(super) fn activate(&mut self, frame: u32) -> Result<String> {
        if !self.ready {
            ensure!(self.route.frame.id() == frame, "invalid root shell");
            self.ready = true;
            return Ok(String::new());
        }
        let pending = self.entering.as_ref().context("no pending nested shell")?;
        let route = &pending.route;
        ensure!(route.frame.id() == frame, "wrong nested shell");
        let mut boundary = String::new();
        if self.continuation.is_none()
            && let Some(slot) = self.foreground.as_ref()
        {
            ensure!(
                matches!(slot.phase, Phase::Claimed),
                "cannot suspend an unclaimed command"
            );
            let record = Arc::clone(&slot.command.record);
            let report = CommandReport {
                elapsed: Some(pending.started.elapsed()),
                outcome: CommandOutcome::HandedOff,
            };
            boundary = self.publish(report)?;
            self.continuation = Some(record);
        }
        let next = self.entering.take().context("missing nested shell route")?;
        self.route.cwd.clone_from(&next.route.cwd);
        self.parents.push(Parent {
            route: core::mem::replace(&mut self.route, next.route),
            continuation: self.continuation.take(),
        });
        Ok(boundary)
    }
    pub(super) fn leave(&mut self, frame: u32, child: ShellFrame) -> Result<String> {
        if self.route.frame.id() == frame
            && self
                .entering
                .as_ref()
                .is_some_and(|pending| pending.route.frame == child)
        {
            self.entering = None;
            return Ok(String::new());
        }
        ensure!(
            self.route.frame == child
                && self
                    .parents
                    .last()
                    .is_some_and(|parent| parent.route.frame.id() == frame),
            "unexpected nested shell exit"
        );
        let parent = self.parents.pop().context("missing parent shell")?;
        self.route = parent.route;
        self.continuation = parent.continuation;
        Ok(String::new())
    }
}
impl Hub {
    pub(in crate::session) fn resumed(&self, child: ShellFrame) -> bool {
        let state = self.state.lock();
        state.route.frame != child && state.continuation.is_none()
    }
    pub(in crate::session) fn awaiting_prompt(&self, child: ShellFrame, frame: u32) -> bool {
        let state = self.state.lock();
        state.route.frame != child
            && state.route.frame.id() == frame
            && state
                .continuation
                .as_ref()
                .is_some_and(|record| !record.released.is_cancelled())
    }
    pub(in crate::session) fn resume_at_prompt(&self, frame: u32, cwd: &str) -> Result<()> {
        let mut state = self.state.lock();
        let Some(record) = state.continuation.as_ref() else {
            return Ok(());
        };
        ensure!(
            state.route.frame.id() == frame,
            "shell changed while resuming prompt"
        );
        record.released.cancel();
        state.continuation = None;
        state.route.cwd = PathBuf::from(cwd);
        drop(state);
        self.changed.notify(usize::MAX);
        Ok(())
    }
}
