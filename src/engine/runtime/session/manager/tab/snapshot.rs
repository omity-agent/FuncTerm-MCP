use super::super::shell_session::ShellSession;
use crate::runtime::protocol::RichText;
use crate::runtime::protocol::{ShellView, ViewResult};
use anyhow::Result;
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(in crate::engine::runtime::session::manager) struct TabSnapshot {
    screen: RichText,
    cwd: String,
    title: String,
    shell_type: crate::shell::ShellChoice,
    idle: bool,
}
impl TabSnapshot {
    pub(super) fn from_session(session: &ShellSession) -> Result<Self> {
        let cwd = crate::foundation::filesystem::path_text(&session.cwd(), "cwd")?;
        let current_screen = session.screen_contents();
        let screen = if current_screen.text.is_empty() {
            RichText {
                text: cwd.clone().into(),
                images: Vec::new(),
            }
        } else {
            current_screen
        };
        let shell_type = session.current_choice();
        Ok(Self {
            screen,
            cwd,
            title: session.title(),
            shell_type,
            idle: !session.is_busy(),
        })
    }
    pub(in crate::engine::runtime::session::manager) fn into_view(self, alive: bool) -> ViewResult {
        let Self {
            screen,
            cwd,
            title,
            shell_type,
            idle,
        } = self;
        let shell = ShellView {
            alive,
            title,
            shell_type,
            cwd,
            idle: !alive || idle,
        };
        ViewResult::Tab {
            shell,
            screen,
            note: String::new(),
        }
    }
    pub(in crate::engine::runtime::session::manager) fn shell_view(self, alive: bool) -> ShellView {
        ShellView {
            alive,
            title: self.title,
            shell_type: self.shell_type,
            cwd: self.cwd,
            idle: !alive || self.idle,
        }
    }
}
