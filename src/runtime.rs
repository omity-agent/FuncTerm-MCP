pub(crate) mod bridge;
pub(crate) mod daemon;
pub(crate) mod ipc;
pub(crate) mod protocol;
pub(crate) use ipc::{client, daemon_lock, service_control, transport};

use anyhow::Result;
use core::time::Duration;
use event_listener::Event;
pub(crate) async fn wait_until(
    changed: &Event,
    limit: Duration,
    mut ready: impl FnMut() -> Result<bool>,
) -> Result<bool> {
    if limit.is_zero() {
        return ready();
    }
    let waiting = async {
        loop {
            let listener = changed.listen();
            if ready()? {
                return Ok(true);
            }
            listener.await;
        }
    };
    match tokio::time::timeout(limit, waiting).await {
        Ok(result) => result,
        Err(_elapsed) => ready(),
    }
}
