mod foreground;
mod nesting;
mod server;
mod transitions;
use super::command::{ManagedCommand, records::CommandRecord};
use crate::foundation::contract::CommandReport;
use crate::runtime::bridge::{Receipt, Reply, Request};
use crate::shell::frame::ShellRoute;
use alloc::sync::Arc;
use anyhow::Result;
use event_listener::Event;
use nesting::{Activation, Parent};
use parking_lot::Mutex;
pub(super) use server::Control;
pub(crate) struct Host {
    pub(crate) service_name: String,
    pub(crate) requests: tokio::sync::mpsc::Sender<HostedShutdown>,
}
pub(crate) struct HostedShutdown {
    pub(crate) settled: Option<event_listener::EventListener>,
    pub(crate) restart: Option<crate::runtime::bridge::Restart>,
}
pub(super) struct Hub {
    host: Arc<Host>,
    state: Mutex<State>,
    pub(super) changed: Event,
}
struct State {
    ready: bool,
    route: ShellRoute,
    foreground: Option<Submission>,
    continuation: Option<Arc<CommandRecord>>,
    parents: Vec<Parent>,
    entering: Option<Activation>,
}
struct Submission {
    command: Arc<ManagedCommand>,
    phase: Phase,
}
enum Phase {
    Pending(Receipt),
    Claimed,
    Reported(CommandReport),
}
impl Hub {
    const fn new(route: ShellRoute, host: Arc<Host>) -> Self {
        Self {
            host,
            changed: Event::new(),
            state: Mutex::new(State {
                ready: false,
                route,
                foreground: None,
                continuation: None,
                parents: Vec::new(),
                entering: None,
            }),
        }
    }
    pub(super) fn ready(&self) -> bool {
        self.state.lock().ready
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
