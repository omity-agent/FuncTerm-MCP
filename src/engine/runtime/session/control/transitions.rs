use super::State;
use crate::engine::command_state::{Receipt, Request};
use crate::foundation::contract::{CommandOutcome, CommandReport};
use anyhow::{Context as _, Result, ensure};
use std::path::PathBuf;
impl State {
    pub(super) fn claim(&mut self, frame: u32) -> Result<Option<Receipt>> {
        ensure!(
            self.ready && self.route.frame.id() == frame,
            "cannot claim on inactive frame"
        );
        self.active
            .as_mut()
            .map(|active| active.pending.take().context("command already claimed"))
            .transpose()
    }
    pub(super) fn apply(&mut self, frame: u32, request: Request) -> Result<String> {
        if matches!(request, Request::Ready) {
            return self.activate(frame);
        }
        if let Request::Leave { child } = request {
            return self.leave(frame, child);
        }
        ensure!(
            self.ready && self.route.frame.id() == frame,
            "inactive shell frame"
        );
        match request {
            Request::Finish {
                id,
                code,
                cwd,
                exit,
                elapsed,
            } => {
                let report = CommandReport {
                    command_id: id,
                    elapsed: elapsed
                        .as_deref()
                        .map(humantime::parse_duration)
                        .transpose()?,
                    cwd,
                    outcome: CommandOutcome::Returned {
                        exit_code: code,
                        shell_exit: exit,
                    },
                };
                self.finish(report)
            }
            Request::Enter {
                child,
                cwd,
                command,
            } => self.enter(child, cwd, command.as_deref()),
            Request::Daemon {
                service_name: _,
                force: _,
                restart: _,
            }
            | Request::Claim
            | Request::Ready
            | Request::Leave { child: _ } => {
                anyhow::bail!("invalid control transition")
            }
        }
    }
    fn finish(&mut self, report: CommandReport) -> Result<String> {
        let active = self.active.as_ref().context("no active submission")?;
        ensure!(
            active.pending.is_none() && report.command_id == active.record.id,
            "completion does not match claimed submission"
        );
        let boundary = if self.route.continuation.is_some() {
            if !report.outcome.exits_shell() {
                self.route.cwd = PathBuf::from(&report.cwd);
                self.route.continuation = None;
            }
            active.record.released.cancel();
            String::new()
        } else {
            active.publish(report)?
        };
        self.active = None;
        Ok(boundary)
    }
}
