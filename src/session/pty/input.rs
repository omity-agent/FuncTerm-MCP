use super::super::command::ManagedCommand;
use super::ShellSession;
use crate::runtime::protocol::{KeyboardInput, RequestRejected};
use alloc::{borrow::Cow, sync::Arc};
use anyhow::{Context as _, Result};
use std::io::Write as _;
impl ShellSession {
    pub(in crate::session) fn write_keyboard_for_running_command(
        &self,
        expected: &Arc<ManagedCommand>,
        input: &KeyboardInput,
    ) -> Result<u64> {
        if !self.holds_command(expected) {
            return Err(RequestRejected::new(
                "manual_write target command ended before input could be written",
            )
            .into());
        }
        let command_id = expected.id();
        tracing::debug!(%command_id, "delivering keyboard input to running command");
        let visible_revision = self.screen.visible_revision()?;
        if self.control.hub.route().continuation.is_some() && expected.capture_finished()? {
            self.write_keyboard(command_id, input)?;
        } else {
            expected.deliver_input(|| self.write_keyboard(command_id, input))?;
        }
        tracing::debug!(%command_id, "keyboard input delivery completed");
        Ok(visible_revision)
    }
    #[expect(
        clippy::pattern_type_mismatch,
        reason = "borrow the request payload without cloning its text or bytes"
    )]
    fn write_keyboard(&self, command_id: &str, input: &KeyboardInput) -> Result<bool> {
        let choice = self.control.hub.route().frame.choice;
        let shell_bytes = match input {
            KeyboardInput::Text(text) => choice.keyboard_bytes(text.as_bytes()),
            #[cfg(windows)]
            KeyboardInput::Bytes(bytes) if choice == crate::shell::ShellChoice::Bash => {
                choice.keyboard_bytes(bytes)
            }
            KeyboardInput::Bytes(bytes) => Cow::Borrowed(bytes.as_slice()),
        };
        let interrupted = shell_bytes.contains(&ETX);
        if interrupted {
            self.screen.defer_window_titles(command_id);
        }
        let mut writer = self.writer.lock();
        for segment in segments(&shell_bytes) {
            writer
                .write_all(segment)
                .context("failed to write to pty")?;
        }
        writer.flush().context("failed to flush pty writer")?;
        drop(writer);
        Ok(interrupted)
    }
    pub(in crate::session) fn reserve(&self, command: Arc<ManagedCommand>) {
        *self.busy.lock() = Some(command);
    }
    pub(in crate::session) fn release(&self, command_id: &str) {
        let mut busy = self.busy.lock();
        if busy.as_ref().map(|command| command.id()) == Some(command_id) {
            *busy = None;
        }
    }
    pub(in crate::session) fn holds_command(&self, expected: &Arc<ManagedCommand>) -> bool {
        self.busy
            .lock()
            .as_ref()
            .is_some_and(|command| Arc::ptr_eq(command, expected))
    }
    pub(in crate::session) fn busy_command(&self) -> Option<Arc<ManagedCommand>> {
        self.busy.lock().clone()
    }
}
const ETX: u8 = 3;
#[cfg(not(windows))]
const INTERRUPT: &[u8] = &[ETX];
#[cfg(windows)]
const INTERRUPT: &[u8] = concat!(
    "\x1b[17;29;0;1;8;1_",
    "\x1b[67;46;3;1;8;1_",
    "\x1b[67;46;3;0;8;1_",
    "\x1b[17;29;0;0;0;1_",
)
.as_bytes();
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
