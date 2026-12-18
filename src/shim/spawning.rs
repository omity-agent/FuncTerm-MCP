use super::real_executable;
use crate::runtime::bridge::console;
use crate::shell::{ShellChoice, ShellStartup};
use anyhow::{Context as _, Result};
use std::ffi::OsString;
#[cfg(windows)]
use std::path::Path;
use std::process::{Child, Command, ExitCode};
pub(super) fn spawn_shell(choice: ShellChoice, startup: ShellStartup) -> Result<Child> {
    let executable = real_executable(choice)?;
    let mut command = process_command(&executable, &startup.args)?;
    command.env_clear().envs(startup.env);
    console::attach_session_stdio(&mut command)?;
    command
        .spawn()
        .with_context(|| format!("failed to spawn {}", choice.canonical_name()))
}
fn process_command(executable: &str, arguments: &[String]) -> Result<Command> {
    #[cfg(windows)]
    if Path::new(executable)
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("cmd") || extension.eq_ignore_ascii_case("bat")
        })
    {
        let command_line = core::iter::once(format!(
            "call {}",
            crate::shell::quote::cmd_string(executable)
        ))
        .chain(
            arguments
                .iter()
                .map(|argument| crate::shell::quote::cmd_string(argument)),
        )
        .collect::<Vec<_>>()
        .join(" ");
        let mut command = Command::new(
            std::env::var_os("ComSpec").context("ComSpec is required to launch a batch shell")?,
        );
        command.args(["/D", "/Q", "/S", "/C", &command_line]);
        return Ok(command);
    }
    let mut command = Command::new(executable);
    command.args(arguments);
    Ok(command)
}

#[cfg(windows)]
pub(crate) fn process_exit(code: i32) -> ExitCode {
    use std::os::windows::process::ExitCodeExt as _;
    ExitCode::from_raw(code.cast_unsigned())
}
#[cfg(unix)]
pub(crate) fn process_exit(code: i32) -> ExitCode {
    let [low, ..] = code.to_le_bytes();
    ExitCode::from(low)
}
#[cfg(unix)]
pub(super) fn command(executable: &str, arguments: &[OsString]) -> Command {
    let mut command = Command::new(executable);
    command.args(arguments);
    command
}
#[cfg(windows)]
pub(super) fn command(executable: &str, _arguments: &[OsString]) -> Command {
    use std::os::windows::{ffi::OsStringExt as _, process::CommandExt as _};
    use windows::Win32::System::Environment::GetCommandLineW;
    let raw = unsafe { GetCommandLineW() };
    let wide = unsafe { raw.as_wide() };
    let mut quoted = false;
    let end = wide
        .iter()
        .position(|&character| {
            if character == u16::from(b'"') {
                quoted = !quoted;
            }
            !quoted && matches!(character, 0x20 | 0x09)
        })
        .unwrap_or(wide.len());
    let (_, tail) = wide.split_at(end);
    let mut command = Command::new(executable);
    command.raw_arg(OsString::from_wide(tail));
    command
}
