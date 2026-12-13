use super::super::tab::{Tab, TabOperation};
use super::ManagedCommand;
use crate::runtime::protocol::{CommandSnapshot, EndReason, ShellView, ViewResult};
use alloc::sync::Arc;
use anyhow::Result;
use core::time::Duration;
impl Tab {
    pub(in crate::engine::runtime::session::manager) async fn command_view(
        self: &Arc<Self>,
        command: &Arc<ManagedCommand>,
        wait_timeout: Duration,
    ) -> Result<ViewResult> {
        command.wait(wait_timeout).await?;
        let managed = Arc::clone(command);
        self.with_operation(move |tab| {
            let shell = tab.current_shell()?;
            let (end_reason, snapshot) = managed.view()?;
            Ok(snapshot.into_view(shell, end_reason))
        })
        .await
    }
}
impl TabOperation {
    pub(in crate::engine::runtime::session::manager) fn current_shell(
        &mut self,
    ) -> Result<ShellView> {
        if let Some(session) = self.active_session()? {
            session.refresh_route()?;
            Ok(self.remember(&session)?.shell_view(true))
        } else {
            Ok(self.snapshot_shell_view())
        }
    }
}
impl CommandSnapshot {
    pub(in crate::engine::runtime::session::manager) fn into_view(
        self,
        mut shell: ShellView,
        end_reason: EndReason,
    ) -> ViewResult {
        shell.title = self.title;
        ViewResult::Command {
            shell,
            command: self.command,
            note: self.note,
            end_reason,
        }
    }
}
