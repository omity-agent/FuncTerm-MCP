use crate::foundation::contract::{
    TERMINAL_MARKER_CODE, TERMINAL_MARKER_END, TERMINAL_MARKER_START,
};
use anyhow::{Context as _, Result};
use std::time::Instant;
use wezterm_escape_parser::{Action, OperatingSystemCommand};
#[derive(Clone)]
pub(crate) struct CommandFences {
    start: compact_str::CompactString,
    end: compact_str::CompactString,
}
impl CommandFences {
    pub(crate) fn new() -> Self {
        Self {
            start: nanoid::nanoid!(),
            end: nanoid::nanoid!(),
        }
    }
    pub(crate) fn start(&self, id: &str) -> String {
        format!("\x1b]9999;{};start;{id}\x1b\\", self.start)
    }
    pub(crate) fn end(&self, id: &str) -> String {
        format!("\x18\x1b]9999;{};end;{id}\x1b\\", self.end)
    }
}
pub(super) enum ProtocolEvent {
    Start(String),
    End(String),
    Prompt(ShellPrompt),
}
pub(crate) struct ShellPrompt {
    pub(crate) frame_id: u32,
    pub(crate) observed_at: Instant,
    pub(crate) cwd: String,
}
#[expect(
    clippy::pattern_type_mismatch,
    reason = "inspect borrowed escape actions without cloning OSC payloads"
)]
pub(super) fn parse(
    action: &Action,
    prompt_marker: &str,
    current: Option<&CommandFences>,
) -> Result<Option<ProtocolEvent>> {
    let Action::OperatingSystemCommand(osc) = action else {
        return Ok(None);
    };
    let OperatingSystemCommand::Unspecified(parameters) = osc.as_ref() else {
        return Ok(None);
    };
    let Some(([code, name], payload)) = parameters.split_first_chunk::<2>() else {
        return Ok(None);
    };
    if code.as_slice() != TERMINAL_MARKER_CODE {
        return Ok(None);
    }
    if name.as_slice() == prompt_marker.as_bytes()
        && let Some(([phase, frame], cwd_fields)) = payload.split_first_chunk::<2>()
        && phase == b"prompt"
    {
        let frame_id = str::from_utf8(frame)?
            .parse()
            .context("invalid terminal prompt frame id")?;
        let cwd = String::from_utf8(cwd_fields.join(b";".as_slice()))
            .context("prompt cwd is not UTF-8")?;
        return Ok(Some(ProtocolEvent::Prompt(ShellPrompt {
            frame_id,
            observed_at: Instant::now(),
            cwd,
        })));
    }
    let (Some(fences), [phase, raw_id]) = (current, payload) else {
        return Ok(None);
    };
    let event = if name.as_slice() == fences.start.as_bytes()
        && phase.as_slice() == TERMINAL_MARKER_START
    {
        ProtocolEvent::Start
    } else if name.as_slice() == fences.end.as_bytes() && phase.as_slice() == TERMINAL_MARKER_END {
        ProtocolEvent::End
    } else {
        return Ok(None);
    };
    let id = str::from_utf8(raw_id).context("terminal marker contains an invalid command id")?;
    Ok(Some(event(id.to_owned())))
}
