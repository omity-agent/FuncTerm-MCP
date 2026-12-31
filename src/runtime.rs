pub(crate) mod bridge;
pub(crate) mod daemon;
pub(crate) mod ipc;
pub(crate) mod protocol;
use anyhow::Result;
use core::time::Duration;
use event_listener::Event;
pub(crate) use ipc::{client, daemon_lock, service_control, transport};
pub(crate) async fn wait_for<T>(
    changed: &Event,
    mut observe: impl FnMut() -> Result<Option<T>>,
) -> Result<T> {
    loop {
        let listener = changed.listen();
        if let Some(value) = observe()? {
            return Ok(value);
        }
        listener.await;
    }
}
pub(crate) async fn wait_until(
    changed: &Event,
    limit: Duration,
    mut ready: impl FnMut() -> Result<bool>,
) -> Result<bool> {
    if limit.is_zero() {
        return ready();
    }
    let waiting = wait_for(changed, || Ok(ready()?.then_some(true)));
    match tokio::time::timeout(limit, waiting).await {
        Ok(result) => result,
        Err(_elapsed) => ready(),
    }
}
