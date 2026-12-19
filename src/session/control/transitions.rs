use super::{Phase, State};
use crate::foundation::contract::{CommandOutcome, CommandReport};
use crate::runtime::bridge::{DaemonReply, DaemonRequest, Receipt, Request};
use anyhow::{Result, ensure};
use std::path::PathBuf;
impl State {
    const fn is_current(&self, frame: u32) -> bool {
        self.ready && self.route.frame.id() == frame
    }
    pub(super) fn claim(&mut self, frame: u32) -> Result<Option<Receipt>> {
        ensure!(self.is_current(frame), "cannot claim on inactive frame");
        let Some(slot) = self.foreground.as_mut() else {
            return Ok(None);
        };
        if matches!(slot.phase, Phase::Reported(_)) {
            return Ok(None);
        }
        let Phase::Pending(receipt) = core::mem::replace(&mut slot.phase, Phase::Claimed) else {
            anyhow::bail!("command already claimed");
        };
        Ok(Some(receipt))
    }
    pub(super) fn apply(&mut self, frame: u32, request: Request) -> Result<String> {
        if matches!(request, Request::Ready) {
            return self.activate(frame);
        }
        if let Request::Leave { child } = request {
            return self.leave(frame, child);
        }
        ensure!(self.is_current(frame), "inactive shell frame");
        match request {
            Request::Finish {
                id,
                code,
                cwd,
                exit,
                elapsed,
            } => {
                let report = CommandReport {
                    elapsed: elapsed
                        .as_deref()
                        .map(humantime::parse_duration)
                        .transpose()?,
                    outcome: CommandOutcome::Returned {
                        exit_code: code,
                        shell_exit: exit,
                    },
                };
                self.finish(&id, cwd, report)
            }
            Request::Enter {
                child,
                cwd,
                command,
            } => self.enter(child, cwd, command.as_deref()),
            Request::Daemon(_) | Request::Claim | Request::Ready | Request::Leave { child: _ } => {
                anyhow::bail!("invalid control transition")
            }
        }
    }
    fn finish(&mut self, id: &str, cwd: String, report: CommandReport) -> Result<String> {
        ensure!(
            self.claimed() == Some(id),
            "completion does not match claimed submission"
        );
        if let Some(record) = self.continuation.as_ref() {
            record.released.cancel();
            if !report.outcome.exits_shell() {
                self.route.cwd = PathBuf::from(cwd);
                self.continuation = None;
            }
            return Ok(String::new());
        }
        let boundary = self.publish(report)?;
        self.route.cwd = PathBuf::from(cwd);
        Ok(boundary)
    }
}
impl super::Hub {
    pub(super) fn prepare_shutdown(
        &self,
        frame: u32,
        request: &DaemonRequest,
    ) -> Result<impl FnOnce(), DaemonReply> {
        if request.service_name != self.host.service_name {
            return Err(DaemonReply::OtherService);
        }
        if !request.force {
            return Err(DaemonReply::ForceRequired);
        }
        let id = request
            .command
            .as_deref()
            .ok_or(DaemonReply::InactiveCommand)?;
        let settled = {
            let state = self.state.lock();
            if !state.is_current(frame) || state.claimed() != Some(id) {
                return Err(DaemonReply::InactiveCommand);
            }
            state
                .foreground
                .as_ref()
                .filter(|slot| matches!(slot.phase, Phase::Claimed))
                .map(|slot| slot.command.settled.listen())
        };
        let permit = self
            .host
            .requests
            .try_reserve()
            .map_err(|_error| DaemonReply::Busy)?;
        let shutdown = super::HostedShutdown {
            settled,
            restart: request.restart,
        };
        Ok(move || permit.send(shutdown))
    }
}
