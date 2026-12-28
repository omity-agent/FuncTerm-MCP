use anyhow::{Context as _, Result};
use core::ffi::{CStr, c_char};
use nix::sys::signal::{SigHandler, Signal, signal};
use scallop::bash;
use std::ffi::OsString;
use std::io::Write as _;
use std::os::unix::ffi::OsStringExt as _;
pub(super) fn run(arguments: &[OsString]) -> Result<i32> {
    let argc = i32::try_from(
        arguments
            .len()
            .checked_add(1)
            .context("too many Bash arguments")?,
    )?;
    let mut args =
        strings(core::iter::once(OsString::from("bash")).chain(arguments.iter().cloned()));
    let mut env = strings(std::env::vars_os().map(|(mut key, value)| {
        key.push("=");
        key.push(value);
        key
    }));
    let mut argv = pointers(&mut args);
    let mut envp = pointers(&mut env);
    unsafe {
        signal(Signal::SIGPIPE, SigHandler::SigDfl)?;
        bash::lib_error_handlers(Some(diagnostic), Some(diagnostic));
        Ok(bash::bash_main(argc, argv.as_mut_ptr(), envp.as_mut_ptr()))
    }
}
fn strings(values: impl Iterator<Item = OsString>) -> Vec<Vec<u8>> {
    values
        .map(|value| {
            let mut bytes = value.into_vec();
            bytes.push(0);
            bytes
        })
        .collect()
}
fn pointers(values: &mut [Vec<u8>]) -> Vec<*mut c_char> {
    values
        .iter_mut()
        .map(|value| value.as_mut_ptr().cast())
        .chain(core::iter::once(core::ptr::null_mut()))
        .collect()
}
extern "C" fn diagnostic(message: *mut c_char) {
    let bytes = unsafe { CStr::from_ptr(message) }.to_bytes();
    let mut stderr = std::io::stderr().lock();
    if let Err(error) = stderr
        .write_all(bytes)
        .and_then(|()| stderr.write_all(b"\n"))
    {
        tracing::error!(%error, "could not write Bash diagnostic");
    }
}
