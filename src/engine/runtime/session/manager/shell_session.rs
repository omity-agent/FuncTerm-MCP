mod cleanup;
#[cfg(windows)]
mod containment;
mod foreground;
mod input;
pub(super) mod process;
use super::command::ManagedCommand;
use crate::runtime::session::control::{Control, Hub};
use crate::runtime::session::records::CommandRecord;
use crate::runtime::session::terminal::{CommandCapture, Terminal};
use crate::shell::frame::ShellFrame;
use alloc::sync::Arc;
use anyhow::{Context as _, Result};
use core::time::Duration;
use parking_lot::Mutex;
use portable_pty::{Child, SlavePty};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
#[derive(bon::Builder)]
pub(super) struct ShellSession {
    control: Control,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    screen: Arc<Terminal>,
    #[builder(skip)]
    busy: Mutex<Option<Arc<ManagedCommand>>>,
    #[builder(skip)]
    terminated: Mutex<bool>,
    command_root: PathBuf,
    command_start_timeout: Duration,
    process_tree: process::ProcessTree,
    #[builder(with = |value: Box<dyn Child + Send + Sync>| Mutex::new(value))]
    child: Mutex<Box<dyn Child + Send + Sync>>,
    #[builder(with = |value: Option<Box<dyn SlavePty + Send>>| Mutex::new(value))]
    slave: Mutex<Option<Box<dyn SlavePty + Send>>>,
    #[builder(with = |value: JoinHandle<()>| Mutex::new(Some(value)))]
    reader: Mutex<Option<JoinHandle<()>>>,
    #[builder(required)]
    directory: Option<tempfile::TempDir>,
}
impl ShellSession {
    pub(super) fn cwd(&self) -> PathBuf {
        self.control.hub.route().cwd
    }
    pub(super) fn command_root(&self) -> &Path {
        &self.command_root
    }
    pub(super) fn hub(&self) -> Arc<Hub> {
        Arc::clone(&self.control.hub)
    }
    pub(super) const fn command_start_timeout(&self) -> Duration {
        self.command_start_timeout
    }
    pub(super) fn terminal(&self) -> Arc<Terminal> {
        Arc::clone(&self.screen)
    }
    pub(super) fn startup_child(&mut self) -> &mut (dyn Child + Send + Sync) {
        self.child.get_mut().as_mut()
    }
    pub(super) fn set_cwd(&self, cwd: PathBuf) {
        self.control.hub.set_cwd(cwd);
    }
    pub(super) fn screen_contents(&self) -> crate::runtime::protocol::RichText {
        self.screen.contents()
    }
    pub(super) fn title(&self) -> String {
        self.screen.title()
    }
    pub(super) fn capture_command(
        &self,
        command_id: &str,
        frame: ShellFrame,
        separate_output: bool,
    ) -> Result<Arc<CommandCapture>> {
        self.screen
            .capture_command(command_id, frame.id(), separate_output)
    }
    pub(super) fn exit_code(&self) -> Result<Option<i32>> {
        Ok(self
            .child
            .lock()
            .try_wait()
            .context("failed to inspect shell exit status")?
            .map(|status| status.exit_code().cast_signed()))
    }
    pub(super) fn write_invocation(
        &self,
        frame: ShellFrame,
        command: &str,
        record: Arc<CommandRecord>,
        separate_output: bool,
    ) -> Result<()> {
        let choice = frame.choice;
        let delivery = choice.dispatch_wakeup(&record.directory)?;
        let command_source = choice.command_source(command);
        let source = if choice == crate::shell::ShellChoice::Cmd {
            fs_err::write(
                record
                    .directory
                    .join(crate::foundation::contract::COMMAND_SCRIPT_FILE),
                command_source,
            )?;
            String::new()
        } else {
            command_source
        };
        self.control
            .hub
            .submit(frame, record, source, separate_output, &self.title())?;
        let Some(invocation) = delivery else {
            return Ok(());
        };
        let mut writer = self.writer.lock();
        writer
            .write_all(invocation.as_bytes())
            .context("failed to write command invocation")?;
        writer.flush().context("failed to flush command invocation")
    }
}
