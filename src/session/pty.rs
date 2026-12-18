mod cleanup;
#[cfg(windows)]
mod containment;
mod launcher;
mod process_watch;
mod spawn_builder;
mod startup;
use crate::runtime::protocol::RequestRejected;
pub(super) use launcher::ShellLauncher;
mod input;
mod process;
use super::command::ManagedCommand;
use crate::session::command::records::CommandRecord;
use crate::session::control::{Control, Hub};
use crate::shell::frame::ShellFrame;
use crate::terminal::Terminal;
use alloc::sync::Arc;
use anyhow::{Context as _, Result};
use core::time::Duration;
use parking_lot::Mutex;
use portable_pty::{Child, SlavePty};
use std::io::Write;
use std::path::PathBuf;
use std::thread::JoinHandle;
#[derive(bon::Builder)]
pub(super) struct ShellSession {
    pub(super) control: Control,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    pub(super) screen: Arc<Terminal>,
    #[builder(skip)]
    busy: Mutex<Option<Arc<ManagedCommand>>>,
    #[builder(skip)]
    terminated: Mutex<bool>,
    pub(super) command_root: PathBuf,
    pub(super) command_start_timeout: Duration,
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
    pub(super) fn dispatch_frame(&self, tab_id: &str) -> Result<ShellFrame> {
        let route = self.control.hub.route();
        let busy = self.busy.lock();
        if let Some(id) = busy
            .as_ref()
            .map(|command| command.id())
            .or(route.continuation.as_deref())
        {
            return Err(RequestRejected::new(format!(
                "The command was not executed because `{tab_id}` is busy with `{id}`"
            ))
            .into());
        }
        drop(busy);
        Ok(route.frame)
    }
    pub(super) fn hub(&self) -> Arc<Hub> {
        Arc::clone(&self.control.hub)
    }
    pub(super) fn terminal(&self) -> Arc<Terminal> {
        Arc::clone(&self.screen)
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
        command: String,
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
            .submit(frame, record, source, separate_output, &self.screen.title())?;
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
