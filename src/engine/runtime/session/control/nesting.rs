use super::{Hub, State, Submission};
pub(super) struct Parent {
    route: crate::shell::frame::ShellRoute,
    active: Option<Submission>,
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
            self.active.as_ref().map(|active| active.record.id.as_str()) == command,
            "nested shell does not belong to current command"
        );
        self.entering = Some(Activation {
            route: child.route(cwd, None),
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
        if let Some(active) = self.active.as_ref()
            && self.route.continuation.is_none()
        {
            ensure!(
                active.pending.is_none(),
                "cannot suspend an unclaimed command"
            );
            boundary = active.publish(CommandReport {
                command_id: active.record.id.clone(),
                elapsed: Some(pending.started.elapsed()),
                cwd: crate::foundation::filesystem::path_text(
                    &route.cwd,
                    "nested working directory",
                )?,
                outcome: CommandOutcome::HandedOff,
            })?;
            self.route.continuation = Some(active.record.id.clone());
        }
        self.route.cwd.clone_from(&route.cwd);
        let next = self.entering.take().context("missing nested shell route")?;
        self.parents.push(Parent {
            route: core::mem::replace(&mut self.route, next.route),
            active: self.active.take(),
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
        self.active = parent.active;
        Ok(String::new())
    }
}
impl Hub {
    pub(in crate::engine::runtime::session) fn resume_at_prompt(
        &self,
        frame: u32,
        cwd: &str,
    ) -> Result<()> {
        let mut state = self.state.lock();
        if state.route.continuation.is_none() {
            return Ok(());
        }
        ensure!(
            state.route.frame.id() == frame,
            "shell changed while resuming prompt"
        );
        let active = state.active.take().context("missing suspended command")?;
        state.route.continuation = None;
        state.route.cwd = PathBuf::from(cwd);
        active.record.released.cancel();
        drop(state);
        self.changed.notify(usize::MAX);
        Ok(())
    }
}
