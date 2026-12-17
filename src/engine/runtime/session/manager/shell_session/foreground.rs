use super::ShellSession;
use crate::runtime::protocol::RequestRejected;
use crate::shell::ShellChoice;
use crate::shell::frame::ShellFrame;
use anyhow::Result;
impl ShellSession {
    pub(in crate::engine::runtime::session::manager) fn current_choice(&self) -> ShellChoice {
        self.control.hub.route().frame.choice
    }
    pub(in crate::engine::runtime::session::manager) fn dispatch_frame(
        &self,
        tab_id: &str,
    ) -> Result<ShellFrame> {
        let route = self.control.hub.route();
        if let Some(id) = route.continuation.as_deref() {
            return Err(RequestRejected::new(format!(
                "The command was not executed because `{tab_id}` is busy with `{id}`"
            ))
            .into());
        }
        Ok(route.frame)
    }
    pub(in crate::engine::runtime::session::manager) fn resuming(&self) -> bool {
        self.control.hub.route().continuation.is_some()
    }
}
