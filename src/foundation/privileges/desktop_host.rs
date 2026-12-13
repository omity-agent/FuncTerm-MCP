use anyhow::{Context as _, Result, ensure};
use std::os::windows::io::{FromRawHandle as _, OwnedHandle};
use windows::Win32::{
    System::Threading::{
        OpenProcess, PROCESS_CREATE_PROCESS, PROCESS_DUP_HANDLE, PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId},
};
pub(crate) fn open() -> Result<OwnedHandle> {
    let shell_window = unsafe { GetShellWindow() };
    ensure!(
        !shell_window.is_invalid(),
        "Windows shell window was not found"
    );
    let mut process_id = 0_u32;
    let thread_id = unsafe { GetWindowThreadProcessId(shell_window, Some(&raw mut process_id)) };
    if thread_id == 0 {
        return Err(windows::core::Error::from_thread())
            .context("failed to resolve Windows shell process");
    }
    ensure!(process_id != 0, "Windows shell process id was not found");
    let access = PROCESS_CREATE_PROCESS | PROCESS_DUP_HANDLE | PROCESS_QUERY_LIMITED_INFORMATION;
    let process = unsafe { OpenProcess(access, false, process_id) }
        .context("failed to open Windows shell process")?;
    Ok(unsafe { OwnedHandle::from_raw_handle(process.0) })
}
