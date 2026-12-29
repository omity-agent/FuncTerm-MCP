mod cleanup;
#[cfg(windows)]
mod containment;
mod launcher;
mod process_watch;
mod spawn_builder;
mod startup;
pub(super) use launcher::ShellLauncher;
mod input;
mod process;
use crate::session::control::{Control, Hub};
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
    pub(super) fn hub(&self) -> Arc<Hub> {
        Arc::clone(&self.control.hub)
    }
    pub(super) fn terminal(&self) -> Arc<Terminal> {
        Arc::clone(&self.screen)
    }
    #[cfg(unix)]
    pub(super) fn exit_code(&self) -> Result<Option<i32>> {
        process_watch::exit_code(self.child.lock().as_ref())
    }
    #[cfg(windows)]
    pub(super) fn exit_code(&self) -> Result<Option<i32>> {
        Ok(self
            .child
            .lock()
            .try_wait()
            .context("failed to inspect shell exit status")?
            .map(|status| status.exit_code().cast_signed()))
    }
    pub(super) fn write_invocation(&self, invocation: &str) -> Result<()> {
        let mut writer = self.writer.lock();
        writer
            .write_all(invocation.as_bytes())
            .context("failed to write command invocation")?;
        writer.flush().context("failed to flush command invocation")
    }
}
