use super::{ShellSession, Tab, TabOperation};
use crate::runtime::protocol::{
    CommandSnapshot, EndReason, RequestRejected, RichText, ShellView, ViewResult,
};
use crate::session::command::ManagedCommand;
use alloc::sync::Arc;
use anyhow::Result;
use core::time::Duration;
impl Tab {
    pub(super) async fn view(self: &Arc<Self>, wait_timeout: Duration) -> Result<ViewResult> {
        let Some((terminal, busy)) =
            self.observe_session(|session| (session.terminal(), session.busy_command()))
        else {
            return self.snapshot_view();
        };
        if let Some(command) = busy {
            command.wait(wait_timeout).await?;
        } else if !wait_timeout.is_zero() {
            let deadline = tokio::time::Instant::now()
                .checked_add(wait_timeout)
                .ok_or_else(|| {
                    RequestRejected::new("wait_timeout exceeds the supported timer range")
                })?;
            tokio::select! {
                () = tokio::time::sleep_until(deadline) => {}
                exited = terminal.wait_for_exit() => { exited?; }
            }
        }
        self.with_operation(super::TabOperation::tab_view).await
    }
    pub(super) async fn command_view(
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
    pub(in crate::session) fn tab_view(&mut self) -> Result<ViewResult> {
        if let Some(session) = self.active_session()? {
            return Ok(TabSnapshot::from_session(&session)?.into_view());
        }
        self.snapshot_view()
    }
    pub(super) fn current_shell(&mut self) -> Result<ShellView> {
        self.active_session()?.map_or_else(
            || self.snapshot_shell_view(),
            |session| session.shell_view(),
        )
    }
}
impl CommandSnapshot {
    pub(super) fn into_view(self, mut shell: ShellView, end_reason: EndReason) -> ViewResult {
        shell.title = self.title;
        ViewResult::Command {
            shell,
            command: self.command,
            note: self.note,
            end_reason,
        }
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct TabSnapshot {
    pub(super) shell: ShellView,
    screen: RichText,
}
impl ShellSession {
    fn shell_view(&self) -> Result<ShellView> {
        let route = self.control.hub.route();
        Ok(ShellView {
            cwd: crate::foundation::filesystem::path_text(&route.cwd, "cwd")?,
            title: self.screen.title(),
            shell_type: route.frame.choice,
            idle: route.continuation.is_none() && self.busy_command().is_none(),
            alive: true,
        })
    }
}
impl TabSnapshot {
    pub(super) fn from_session(session: &ShellSession) -> Result<Self> {
        let shell = session.shell_view()?;
        let mut screen = session.screen.contents();
        if screen.text.is_empty() {
            screen = RichText {
                text: shell.cwd.clone().into(),
                images: Vec::new(),
            };
        }
        Ok(Self { shell, screen })
    }
    pub(super) fn into_view(self) -> ViewResult {
        ViewResult::Tab {
            shell: self.shell,
            screen: self.screen,
            note: String::new(),
        }
    }
}
