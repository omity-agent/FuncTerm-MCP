use crate::foundation::contract::{STDERR_FILE, STDOUT_FILE};
use anyhow::Result;
use std::io::Write as _;
use std::os::windows::io::AsRawHandle as _;
use std::path::Path;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Console::{
    GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
};
pub(super) fn capture<T>(directory: &Path, execute: impl FnOnce() -> Result<T>) -> Result<T> {
    let stdout = fs_err::File::create(directory.join(STDOUT_FILE))?;
    let stderr = fs_err::File::create(directory.join(STDERR_FILE))?;
    std::io::stdout().flush()?;
    let original_out = unsafe { GetStdHandle(STD_OUTPUT_HANDLE)? };
    let original_err = unsafe { GetStdHandle(STD_ERROR_HANDLE)? };
    unsafe {
        SetStdHandle(STD_OUTPUT_HANDLE, HANDLE(stdout.as_raw_handle()))?;
    }
    let result = (|| {
        unsafe {
            SetStdHandle(STD_ERROR_HANDLE, HANDLE(stderr.as_raw_handle()))?;
        }
        let value = execute();
        std::io::stdout().flush()?;
        std::io::stderr().flush()?;
        value
    })();
    let restored_out = unsafe { SetStdHandle(STD_OUTPUT_HANDLE, original_out) };
    unsafe {
        SetStdHandle(STD_ERROR_HANDLE, original_err)?;
    }
    restored_out?;
    result
}
