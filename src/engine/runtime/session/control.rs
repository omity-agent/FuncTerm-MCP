mod nesting;
mod transitions;
use nesting::{Activation, Parent};
mod server;
use super::records::CommandRecord;
use crate::engine::command_state::{Receipt, Reply, Request};
use crate::foundation::contract::{self, CommandReport};
use crate::shell::frame::{ShellFrame, ShellRoute};
use alloc::sync::Arc;
use anyhow::{Result, ensure};
use event_listener::Event;
use parking_lot::Mutex;
pub(super) use server::Control;
use std::path::PathBuf;
pub(crate) struct Host {
    pub(crate) service_name: String,
    pub(crate) requests: tokio::sync::mpsc::Sender<HostedShutdown>,
}
pub(crate) struct HostedShutdown {
    pub(crate) settled: Option<event_listener::EventListener>,
    pub(crate) restart: Option<crate::engine::command_state::Restart>,
}
pub(super) struct Hub {
    host: Arc<Host>,
    pub(super) marker: String,
    state: Mutex<State>,
    pub(super) changed: Arc<Event>,
}
struct State {
    ready: bool,
    route: ShellRoute,
    active: Option<Submission>,
    parents: Vec<Parent>,
    entering: Option<Activation>,
}
struct Submission {
    record: Arc<CommandRecord>,
    pending: Option<Receipt>,
}
impl Hub {
    fn new(route: ShellRoute, marker: String, host: Arc<Host>) -> Self {
        Self {
            marker,
            host,
            changed: Arc::default(),
            state: Mutex::new(State {
                ready: false,
                route,
                active: None,
                parents: Vec::new(),
                entering: None,
            }),
        }
    }
    pub(super) fn ready(&self) -> bool {
        self.state.lock().ready
    }
    pub(super) fn route(&self) -> ShellRoute {
        self.state.lock().route.clone()
    }
    pub(super) fn set_cwd(&self, cwd: PathBuf) {
        self.state.lock().route.cwd = cwd;
    }
    pub(super) fn submit(
        &self,
        frame: ShellFrame,
        record: Arc<CommandRecord>,
        source: String,
        separate_output: bool,
        title: &str,
    ) -> Result<()> {
        let mut state = self.state.lock();
        ensure!(
            state.ready && state.route.frame == frame && state.active.is_none(),
            "shell is not ready for submission"
        );
        #[cfg(windows)]
        contract::validate_window_title(title)?;
        let pending = Receipt {
            command_id: record.id.clone(),
            directory: crate::foundation::filesystem::path_text(
                &record.directory,
                "command directory",
            )?,
            working_directory: crate::foundation::filesystem::path_text(
                &state.route.cwd,
                "working directory",
            )?,
            separate_output,
            source,
            #[cfg(windows)]
            title: title.to_owned(),
            #[cfg(windows)]
            start: record.fence("start"),
            #[cfg(unix)]
            start: format!(
                "{}{}",
                contract::window_title_sequence(title)?,
                record.fence("start")
            ),
        };
        state.active = Some(Submission {
            record,
            pending: Some(pending),
        });
        drop(state);
        self.changed.notify(usize::MAX);
        Ok(())
    }
    pub(super) fn interrupt(&self, id: &str) {
        let mut state = self.state.lock();
        if state
            .active
            .as_ref()
            .is_some_and(|active| active.record.id == id)
        {
            state.active = None;
        }
    }
    async fn handle(&self, frame: u32, request: Request) -> Result<Reply> {
        if matches!(request, Request::Claim) {
            loop {
                let changed = self.changed.listen();
                let claimed = self.state.lock().claim(frame)?;
                if let Some(receipt) = claimed {
                    return Ok(Reply {
                        receipt: Some(receipt),
                        boundary: String::new(),
                    });
                }
                changed.await;
            }
        }
        let boundary = self.state.lock().apply(frame, request)?;
        self.changed.notify(usize::MAX);
        Ok(Reply {
            boundary,
            receipt: None,
        })
    }
}
impl Submission {
    fn publish(&self, report: CommandReport) -> Result<String> {
        self.record
            .report
            .set(report)
            .map_err(|_duplicate| anyhow::anyhow!("duplicate completion"))?;
        Ok(self.record.fence("end"))
    }
}
