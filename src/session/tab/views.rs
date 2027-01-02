use super::{ShellSession, Tab, TabOperation};
use crate::runtime::protocol::{RequestRejected, RichText, ShellView, ViewResult};
use crate::session::command::ManagedCommand;
use alloc::sync::Arc;
use anyhow::Result;
use core::time::Duration;
impl Tab {
    pub(super) async fn view(
        self: &Arc<Self>,
        wait_timeout: Duration,
        skip: usize,
    ) -> Result<ViewResult> {
        let Some((terminal, busy)) = self
            .observe_session(|session| (session.terminal(), session.control.hub.busy_command()))
        else {
            return self.with_operation(move |tab| tab.screen_view(skip)).await;
        };
        if let Some(command) = busy {
            command.wait(wait_timeout).await;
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
        self.with_operation(move |tab| tab.screen_view(skip)).await
    }
    pub(super) async fn command_view(
        self: &Arc<Self>,
        command: &Arc<ManagedCommand>,
        wait_timeout: Duration,
        skip: usize,
    ) -> Result<ViewResult> {
        command.wait(wait_timeout).await;
        let managed = Arc::clone(command);
        self.with_operation(move |tab| {
            let shell = tab.current_shell()?;
            let result = managed.view()?;
            result.snapshot.view(shell, result.reason, &tab.store, skip)
        })
        .await
    }
}
impl TabOperation {
    pub(in crate::session) fn tab_view(&mut self) -> Result<ViewResult> {
        self.screen_view(0)
    }
    fn screen_view(&mut self, skip: usize) -> Result<ViewResult> {
        let mut snapshot = self.active_session()?.map_or_else(
            || self.snapshot().cloned(),
            |session| TabSnapshot::from_session(&session),
        )?;
        self.store.skip(&mut snapshot.screen, skip)?;
        Ok(snapshot.into_view())
    }
    pub(super) fn current_shell(&mut self) -> Result<ShellView> {
        self.active_session()?.map_or_else(
            || self.snapshot_shell_view(),
            |session| session.shell_view(),
        )
    }
}

#[derive(Clone)]
pub(super) struct TabSnapshot {
    pub(super) shell: ShellView,
    pub(super) screen: RichText,
}
impl ShellSession {
    fn shell_view(&self) -> Result<ShellView> {
        let (route, idle) = self.control.hub.status();
        Ok(ShellView {
            cwd: crate::foundation::filesystem::path_text(&route.cwd, "cwd")?,
            title: self.screen.title(),
            shell_type: route.frame.choice,
            idle,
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
