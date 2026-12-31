use crate::terminal::Terminal;
use alloc::sync::Arc;
use anyhow::{Context as _, Result, bail};
use portable_pty::Child;
#[cfg(windows)]
use std::os::windows::io::{AsRawHandle as _, BorrowedHandle, OwnedHandle};
use std::thread;
use tokio_util::sync::CancellationToken;
#[cfg(windows)]
use windows::Win32::{
    Foundation::{HANDLE, WAIT_FAILED, WAIT_OBJECT_0},
    System::Threading::{INFINITE, WaitForSingleObject},
};
pub(super) fn monitor_child(
    child: &(dyn Child + Send + Sync),
    exited: CancellationToken,
    screen: Arc<Terminal>,
) -> Result<()> {
    let process = observe_process(child)?;
    let spawn_result = thread::Builder::new()
        .name("functerm-shell-lifetime".to_owned())
        .spawn(move || {
            let result = wait_for_process(process);
            match result.as_ref() {
                Ok(&()) => screen.process_exited(),
                Err(error) => {
                    screen.process_failed(format!("shell process monitor failed: {error:#}"));
                }
            }
            exited.cancel();
        });
    spawn_result.context("failed to start shell process monitor")?;
    Ok(())
}
#[cfg(windows)]
fn observe_process(child: &(dyn Child + Send + Sync)) -> Result<OwnedHandle> {
    let raw_handle = child
        .as_raw_handle()
        .context("shell child has no Windows process handle")?;
    let borrowed = unsafe { BorrowedHandle::borrow_raw(raw_handle) };
    borrowed
        .try_clone_to_owned()
        .context("failed to duplicate shell handle")
}
#[cfg(windows)]
fn wait_for_process(handle: OwnedHandle) -> Result<()> {
    let wait_result = unsafe { WaitForSingleObject(HANDLE(handle.as_raw_handle()), INFINITE) };
    let result = match wait_result {
        WAIT_OBJECT_0 => Ok(()),
        WAIT_FAILED => {
            Err(std::io::Error::last_os_error()).context("failed to wait for shell process")
        }
        unexpected => bail!("unexpected shell process wait result {unexpected:?}"),
    };
    drop(handle);
    result
}
#[cfg(unix)]
pub(super) fn observe_process(child: &dyn Child) -> Result<rustix::process::Pid> {
    let raw = child
        .process_id()
        .context("shell child has no Unix process id")?;
    let pid = i32::try_from(raw).context("shell process id exceeds the Unix pid range")?;
    anyhow::ensure!(pid > 1_i32, "invalid shell process group");
    rustix::process::Pid::from_raw(pid).context("shell process id is zero")
}
#[cfg(unix)]
pub(super) fn exit_code(child: &(dyn Child + Send + Sync)) -> Result<Option<i32>> {
    poll_exit(observe_process(child)?)
}
#[cfg(unix)]
pub(super) fn poll_exit(pid: rustix::process::Pid) -> Result<Option<i32>> {
    use rustix::process::{WaitId, WaitIdOptions, waitid};
    let options = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT | WaitIdOptions::NOHANG;
    let status = rustix::io::retry_on_intr(|| waitid(WaitId::Pid(pid), options))
        .context("failed to inspect shell exit status")?;
    Ok(status.map(|info| info.exit_status().unwrap_or(1_i32)))
}
#[cfg(unix)]
fn wait_for_process(pid: rustix::process::Pid) -> Result<()> {
    use rustix::io::{Errno, retry_on_intr};
    use rustix::process::{WaitId, WaitIdOptions, waitid};
    let result = retry_on_intr(|| {
        waitid(
            WaitId::Pid(pid),
            WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
        )
    });
    match result {
        Ok(Some(_)) | Err(Errno::CHILD) => Ok(()),
        Ok(None) => bail!("blocking shell process observation returned no status"),
        Err(error) => Err(error).context("failed to observe shell process exit"),
    }
}
use std::io::Read;
use std::thread::JoinHandle;
pub(super) fn start_reader(
    terminal: Arc<Terminal>,
    mut owned_reader: Box<dyn Read + Send>,
    on_reader_exit: impl FnOnce() + Send + 'static,
) -> std::io::Result<JoinHandle<()>> {
    thread::Builder::new()
        .name("functerm-pty-reader".to_owned())
        .spawn(move || {
            read_pty(&terminal, &mut owned_reader);
            on_reader_exit();
        })
}
fn read_pty(terminal: &Terminal, owned_reader: &mut dyn Read) {
    let mut buffer = [0_u8; 8192];
    loop {
        let read_len = match owned_reader.read(&mut buffer) {
            Ok(0) => {
                terminal.reader_closed();
                return;
            }
            Ok(length) => length,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => {
                tracing::error!(%error, "failed to read PTY output");
                terminal.reader_failed(&format!("failed to read PTY output: {error}"));
                return;
            }
        };
        let Some(chunk) = buffer.get(..read_len) else {
            terminal.reader_failed("PTY reader returned an invalid byte count");
            tracing::error!(read_len, "PTY reader returned an invalid byte count");
            return;
        };
        tracing::trace!(output = ?String::from_utf8_lossy(chunk), "terminal PTY output");
        if let Err(error) = terminal.process(chunk) {
            tracing::error!(error = format!("{error:#}"), "failed to process PTY output");
            return;
        }
    }
}
