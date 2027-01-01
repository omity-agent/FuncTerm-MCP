use super::Tab;
use crate::runtime::protocol::RequestRejected;
use alloc::sync::Arc;
use anyhow::{Context as _, Result, bail};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
enum State {
    Starting(CancellationToken),
    Ready(Arc<Tab>),
    Cancelled,
    Rejected(String),
    Failed,
}

pub(in crate::session) struct Registration(watch::Sender<State>);

#[derive(Clone)]
pub(super) struct TabHandle(watch::Receiver<State>);

impl Registration {
    pub(super) fn new(stopping: CancellationToken) -> (Self, TabHandle) {
        let (sender, receiver) = watch::channel(State::Starting(stopping));
        (Self(sender), TabHandle(receiver))
    }

    pub(in crate::session) fn complete(self, id: &str, result: Result<Arc<Tab>>, cancelled: bool) {
        let outcome = match result {
            Ok(tab) => State::Ready(tab),
            Err(_error) if cancelled => State::Cancelled,
            Err(error) => match error.downcast::<RequestRejected>() {
                Ok(RequestRejected(message)) => State::Rejected(message),
                Err(failure) => {
                    tracing::error!(%id, "Tab startup failed");
                    tracing::debug!(%id, error = format!("{failure:#}"), "Tab startup failure details");
                    State::Failed
                }
            },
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
                State::Rejected(message) => return Err(RequestRejected::new(message).into()),
                State::Failed => bail!("Tab startup failed"),
            }
            self.0
                .changed()
                .await
                .context("Tab startup task ended without publishing a result")?;
        }
    }
}
