use super::collection::EntryResult;
use crate::runtime::protocol::{
    CommandPresentation, EndReason, Payload, ShellPresentation, ViewResult,
    format::{Document, command_document, tab_created_plain_text, tab_document},
};
use anyhow::{Result, bail, ensure};
use rmcp::serde_json::Value;
use serde::Serialize;
pub(super) fn processing(
    response: rmcp::model::CallToolResponse,
    measurement: Option<crate::runtime::protocol::time_consumption::ProcessingTime>,
) -> Result<rmcp::model::CallToolResponse, rmcp::ErrorData> {
    let rmcp::model::CallToolResponse::Complete(mut result) = response else {
        return Ok(response);
    };
    if let Some(data) = measurement {
        let value = rmcp::serde_json::to_value(data).map_err(internal_error)?;
        result
            .meta
            .get_or_insert_default()
            .0
            .insert("functerm/processing".to_owned(), value);
    }
    Ok(result.into())
}
pub(super) fn internal_error(error: impl core::fmt::Display) -> rmcp::ErrorData {
    tracing::error!("MCP runtime failed to complete the tool call");
    tracing::debug!(error = format!("{error:#}"), "MCP runtime failure details");
    rmcp::ErrorData::internal_error("FuncTerm could not complete the tool call", None)
}
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub(super) struct NewTabOutput<'payload> {
    pub(super) tab_id: &'payload str,
}
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub(super) struct ManualWriteOutput<'payload> {
    pub(super) shell: ShellPresentation<'payload>,
    pub(super) screen: &'payload str,
    pub(super) note: &'payload str,
}
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub(super) struct RunOutput<'payload> {
    pub(super) shell: ShellPresentation<'payload>,
    pub(super) command: CommandPresentation<'payload>,
    pub(super) note: &'payload str,
}
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub(super) struct ViewOutput<'payload> {
    pub(super) shell: ShellPresentation<'payload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) screen: Option<&'payload str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) command: Option<CommandPresentation<'payload>>,
    pub(super) note: &'payload str,
}
pub(super) struct EntryOutput {
    pub(super) document: Document,
    pub(super) value: Value,
}
pub(super) fn present(payload: Payload) -> Result<EntryOutput> {
    let (view, include_alive, id) = match payload {
        Payload::TabCreated { tab_id } => {
            return tool_result(
                Document {
                    text: tab_created_plain_text(&tab_id),
                    images: Vec::new(),
                },
                NewTabOutput { tab_id: &tab_id },
            );
        }
        Payload::KeyboardWritten { view } => (view, false, None),
        Payload::CommandAccepted { command_id, view } => (view, false, Some(command_id)),
        Payload::View(view) => (view, true, None),
        Payload::Pong | Payload::ShutdownComplete | Payload::TabClosed { tab_id: _ } => {
            bail!("unexpected daemon response for MCP tool")
        }
    };
    match view {
        ViewResult::Tab {
            shell,
            screen,
            note,
        } => {
            ensure!(id.is_none(), "expected a command result");
            let status = shell.presentation(include_alive);
            let doc = tab_document(&status, &screen, &note);
            let data = ManualWriteOutput {
                shell: status,
                screen: &screen.text,
                note: &note,
            };
            tool_result(doc, data)
        }
        ViewResult::Command {
            shell,
            command,
            note,
            end_reason,
        } => {
            ensure!(
                end_reason != EndReason::CommandFailed,
                "command was stopped after a runtime failure"
            );
            ensure!(include_alive || id.is_some(), "expected a Tab view");
            let status = shell.presentation(include_alive);
            let doc = command_document(&status, &command, &note, id.as_deref());
            let data = RunOutput {
                shell: status,
                command: command.presentation(id.as_deref()),
                note: &note,
            };
            tool_result(doc, data)
        }
    }
}
fn tool_result(document: Document, result: impl Serialize) -> Result<EntryOutput> {
    Ok(EntryOutput {
        document,
        value: rmcp::serde_json::to_value(EntryResult::Success { result })?,
    })
}
