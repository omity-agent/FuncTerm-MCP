use super::Tab;
use crate::runtime::protocol::{Failure, RequestRejected, RuntimeFailure};
use alloc::sync::Arc;
use anyhow::{Context as _, Result};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
enum State {
    Starting(CancellationToken),
    Ready(Arc<Tab>),
    Cancelled,
    Failed(Failure),
}

pub(in crate::session) struct Registration(watch::Sender<State>);

#[derive(Clone)]
pub(super) struct TabHandle(watch::Receiver<State>);

impl Registration {
    pub(super) fn new(stopping: CancellationToken) -> (Self, TabHandle) {
        let (sender, receiver) = watch::channel(State::Starting(stopping));
        (Self(sender), TabHandle(receiver))
    }

    pub(in crate::session) fn complete(
        self,
        shell: crate::shell::ShellChoice,
        result: Result<Arc<Tab>>,
        cancelled: bool,
    ) {
        let outcome = match result {
            Ok(tab) => State::Ready(tab),
            Err(_error) if cancelled => State::Cancelled,
            Err(error) => State::Failed(Failure::capture(&error, RuntimeFailure::Launch(shell))),
        };
        self.0.send_replace(outcome);
    }
}

impl TabHandle {
    pub(super) fn active(&self) -> Option<Arc<Tab>> {
        let state = self.0.borrow().clone();
        if let State::Ready(tab) = state
            && tab.has_session()
        {
            return Some(tab);
        }
        None
    }

    pub(super) async fn close(self) -> Result<()> {
        if let Some(tab) = self.resolve(true).await? {
            tab.close().await?;
        }
        Ok(())
    }

    pub(super) async fn ready(self, id: &str) -> Result<Arc<Tab>> {
        self.resolve(false).await?.ok_or_else(|| {
            RequestRejected::new(format!("Tab {id} was closed before startup completed")).into()
        })
    }

    async fn resolve(mut self, close: bool) -> Result<Option<Arc<Tab>>> {
        loop {
            let state = self.0.borrow_and_update().clone();
            match state {
                State::Starting(stopping) => {
                    if close {
                        stopping.cancel();
                    }
                }
                State::Ready(tab) => return Ok(Some(tab)),
                State::Cancelled => return Ok(None),
                State::Failed(failure) => return Err(failure.into_error()),
            }
            self.0
                .changed()
                .await
                .context("Tab startup task ended without publishing a result")?;
        }
    }
}
