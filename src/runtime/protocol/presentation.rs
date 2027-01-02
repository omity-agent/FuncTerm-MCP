use super::{CommandOutput, CommandView, ShellView};
use serde::Serialize;
use std::path::Path;
use sugar_path::SugarPath as _;
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub(crate) struct ShellPresentation<'view> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) alive: Option<bool>,
    pub(crate) title: &'view str,
    #[serde(rename = "type")]
    pub(crate) shell_type: &'static str,
    pub(crate) cwd: String,
    pub(crate) idle: bool,
}
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub(crate) struct CommandPresentation<'view> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) command_id: Option<&'view str>,
    #[serde(flatten)]
    pub(crate) output: OutputPresentation<'view>,
    pub(crate) total_output_tokens: usize,
    pub(crate) exit_code: Option<i32>,
    pub(crate) time_consumption: String,
    pub(crate) finished: bool,
}
impl ShellView {
    pub(crate) fn presentation(&self, include_alive: bool) -> ShellPresentation<'_> {
        ShellPresentation {
            alive: include_alive.then_some(self.alive),
            title: &self.title,
            shell_type: self.shell_type.display_name(),
            cwd: Path::new(&self.cwd).normalize().to_slash().into_owned(),
            idle: self.idle,
        }
    }
}
impl CommandView {
    pub(crate) fn presentation<'view>(
        &'view self,
        command_id: Option<&'view str>,
    ) -> CommandPresentation<'view> {
        CommandPresentation {
            command_id,
            output: self.output.presentation(),
            total_output_tokens: self.total_output_tokens,
            exit_code: self.exit_code,
            time_consumption: super::time_consumption::milliseconds(self.time_consumption),
            finished: self.finished,
        }
    }
}
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub(crate) enum OutputPresentation<'view> {
    Separated {
        stdout: &'view str,
        stderr: &'view str,
    },
    Terminal {
        output: &'view str,
    },
}
impl CommandOutput {
    #[expect(
        clippy::pattern_type_mismatch,
        reason = "borrow output buffers without cloning or ref bindings"
    )]
    fn presentation(&self) -> OutputPresentation<'_> {
        match self {
            Self::Separated { stdout, stderr } => OutputPresentation::Separated {
                stdout: &stdout.text,
                stderr: &stderr.text,
            },
            Self::Terminal { output } => OutputPresentation::Terminal {
                output: &output.text,
            },
        }
    }
}

use super::{
    Payload, ViewResult,
    format::{command_document, element, tab_created_plain_text, tab_document},
};
impl Payload {
    pub(crate) fn into_plain_text(self) -> String {
        match self {
            Self::Pong { http_address: _ } => element("PONG", ""),
            Self::ShutdownComplete => element("DAEMON_STOPPED", ""),
            Self::TabCreated { tab_id, shell_type } => {
                tab_created_plain_text(&tab_id, shell_type.display_name())
            }
            Self::TabClosed { tab_id } => element("TAB_CLOSED", &tab_id),
            Self::KeyboardWritten { view } => view.plain_text(false, None),
            Self::CommandAccepted { command_id, view } => view.plain_text(false, Some(&command_id)),
            Self::View(view) => view.into_plain_text(),
        }
    }
}
impl ViewResult {
    pub(crate) fn into_plain_text(self) -> String {
        self.plain_text(true, None)
    }
    fn plain_text(self, include_alive: bool, command_id: Option<&str>) -> String {
        match self {
            Self::Tab {
                shell,
                screen,
                note,
            } => tab_document(&shell.presentation(include_alive), &screen, &note).replay(),
            Self::Command {
                shell,
                command,
                note,
                end_reason: _,
            } => command_document(
                &shell.presentation(include_alive),
                &command,
                &note,
                command_id,
            )
            .replay(),
        }
    }
}
