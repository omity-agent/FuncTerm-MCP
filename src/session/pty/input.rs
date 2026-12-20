use super::super::command::ManagedCommand;
use super::ShellSession;
use crate::runtime::protocol::KeyboardInput;
use alloc::borrow::Cow;
use anyhow::{Context as _, Result};
use std::io::Write as _;
impl ShellSession {
    #[expect(
        clippy::pattern_type_mismatch,
        reason = "borrow the request payload without cloning its text or bytes"
    )]
    pub(in crate::session) fn write_keyboard_for_running_command(
        &self,
        expected: &ManagedCommand,
        input: &KeyboardInput,
    ) -> Result<u64> {
        let command_id = expected.id();
        tracing::debug!(%command_id, "delivering keyboard input to running command");
        let bytes = match input {
            KeyboardInput::Text(text) => text.as_bytes(),
            KeyboardInput::Bytes(bytes) => bytes.as_slice(),
        };
        let (revision, choice) = self.screen.prepare_input(
            command_id,
            &expected.capture,
            bytes.contains(&ETX),
            |window| self.control.hub.input_target(expected, window),
        )?;
        let shell_bytes = match input {
            KeyboardInput::Text(_) => choice.keyboard_bytes(bytes),
            #[cfg(windows)]
            KeyboardInput::Bytes(_) if choice == crate::shell::ShellChoice::Bash => {
                choice.keyboard_bytes(bytes)
            }
            KeyboardInput::Bytes(_) => Cow::Borrowed(bytes),
        };
        let mut writer = self.writer.lock();
        for segment in segments(&shell_bytes) {
            writer
                .write_all(segment)
                .context("failed to write to pty")?;
        }
        writer.flush().context("failed to flush pty writer")?;
        drop(writer);
        tracing::debug!(%command_id, "keyboard input delivery completed");
        Ok(revision)
    }
}
const ETX: u8 = 3;
#[cfg(not(windows))]
const fn segments(bytes: &[u8]) -> [&[u8]; 1] {
    [bytes]
}
#[cfg(windows)]
const INTERRUPT: &[u8] = concat!(
    "\x1b[17;29;0;1;8;1_",
    "\x1b[67;46;3;1;8;1_",
    "\x1b[67;46;3;0;8;1_",
    "\x1b[17;29;0;0;0;1_",
)
.as_bytes();
#[cfg(windows)]
fn segments(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes
        .split_inclusive(|byte| *byte == ETX)
        .flat_map(|chunk| {
            chunk
                .strip_suffix(&[ETX])
                .map_or([chunk, &[]], |data| [data, INTERRUPT])
        })
        .filter(|segment| !segment.is_empty())
}
