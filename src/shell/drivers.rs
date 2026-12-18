mod bun;
mod command_prompt;
mod nushell;
mod powershell;
mod python;
mod unix_shell;
use super::ShellChoice;
use crate::foundation::contract::DISPATCHER_COMMAND;
use alloc::borrow::Cow;
use anyhow::{Result, bail};
use std::ffi::OsString;
use std::path::Path;
#[derive(Clone, Copy)]
pub(crate) struct StartupContext<'value> {
    pub(crate) marker: &'value str,
    pub(crate) frame_id: u32,
    pub(crate) cwd: &'value Path,
    pub(crate) startup_directory: &'value Path,
    pub(crate) load_profile: bool,
    pub(crate) ignore_shell_style: bool,
    pub(crate) environment: &'value crate::foundation::environment::EnvironmentSnapshot,
}
pub(crate) struct DriverStartup {
    pub(crate) args: Vec<String>,
    pub(crate) env: Vec<(String, String)>,
}
pub(crate) fn startup(choice: ShellChoice, context: StartupContext<'_>) -> Result<DriverStartup> {
    match choice {
        ShellChoice::PowerShell => powershell::startup(context),
        #[cfg(unix)]
        ShellChoice::Bash => unix_shell::bash_startup(context),
        #[cfg(windows)]
        ShellChoice::Bash => Ok(DriverStartup {
            args: vec![super::shims::BASH_SESSION.to_owned()],
            env: Vec::new(),
        }),
        ShellChoice::NuShell => nushell::startup(context),
        ShellChoice::Zsh => unix_shell::zsh_startup(context),
        ShellChoice::Cmd => command_prompt::startup(context),
        ShellChoice::Bun => bun::startup(context),
        ShellChoice::Python => python::startup(context),
    }
}
pub(crate) fn dispatch_wakeup(choice: ShellChoice, directory: &Path) -> Result<Option<String>> {
    let (mut line, terminator) = match choice {
        ShellChoice::PowerShell | ShellChoice::Bun | ShellChoice::Python => return Ok(None),
        ShellChoice::Bash if cfg!(windows) => return Ok(None),
        ShellChoice::Bash | ShellChoice::Zsh => (
            r#"builtin eval -- "$(functerm_dispatch_source "$?")""#.to_owned(),
            '\n',
        ),
        ShellChoice::Cmd => (DISPATCHER_COMMAND.to_owned(), '\r'),
        ShellChoice::NuShell => (
            nushell::invocation(directory)?,
            if cfg!(windows) { '\r' } else { '\n' },
        ),
    };
    if line.contains(['\r', '\n']) {
        bail!("invalid multiline shell wakeup");
    }
    line.push(terminator);
    Ok(Some(line))
}
pub(crate) fn keyboard_bytes(choice: ShellChoice, bytes: &[u8]) -> Cow<'_, [u8]> {
    match choice {
        ShellChoice::PowerShell => powershell::keyboard_bytes(bytes),
        #[cfg(windows)]
        ShellChoice::Bash => console_keys(bytes),
        #[cfg(unix)]
        ShellChoice::Bash => Cow::Borrowed(bytes),
        ShellChoice::NuShell
        | ShellChoice::Zsh
        | ShellChoice::Cmd
        | ShellChoice::Bun
        | ShellChoice::Python => Cow::Borrowed(bytes),
    }
}
pub(crate) fn command_source(choice: ShellChoice, source: &str) -> String {
    let normalized = source.replace("\r\n", "\n");
    if choice == ShellChoice::Cmd {
        normalized
            .split('\n')
            .map(command_prompt::encode_interactive_line)
            .collect::<Vec<_>>()
            .join("\r\n")
    } else {
        normalized
    }
}
pub(crate) fn interactive_arguments(choice: ShellChoice, arguments: &[OsString]) -> bool {
    match choice {
        ShellChoice::PowerShell => powershell::interactive_arguments(arguments),
        ShellChoice::Bash | ShellChoice::Zsh => {
            unix_shell::interactive_arguments(choice, arguments)
        }
        ShellChoice::NuShell => nushell::interactive_arguments(arguments),
        ShellChoice::Cmd => command_prompt::interactive_arguments(arguments),
        ShellChoice::Bun => bun::interactive_arguments(arguments),
        ShellChoice::Python => python::interactive_arguments(arguments),
    }
}
pub(crate) fn from_shim_name(value: &str) -> Option<ShellChoice> {
    let normalized = value.to_ascii_lowercase();
    ShellChoice::all().iter().copied().find(|choice| {
        choice
            .shim_executable_names()
            .contains(&normalized.as_str())
    })
}
pub(super) fn os_strings_lower(arguments: &[OsString]) -> Option<Vec<String>> {
    arguments
        .iter()
        .map(|argument| argument.to_str().map(str::to_ascii_lowercase))
        .collect()
}
#[cfg(windows)]
fn console_keys(bytes: &[u8]) -> Cow<'_, [u8]> {
    use core::fmt::Write as _;
    let Ok(text) = core::str::from_utf8(bytes) else {
        return Cow::Borrowed(bytes);
    };
    if !text.chars().any(|ch| ch.len_utf16() == 2) {
        return Cow::Borrowed(bytes);
    }
    let mut encoded = String::with_capacity(bytes.len());
    for ch in text.chars() {
        if ch.len_utf16() == 1 {
            encoded.push(ch);
        } else {
            for unit in ch.encode_utf16(&mut [0; 2]) {
                write!(encoded, "\x1b[0;0;{unit};1;0;1_").unwrap();
            }
        }
    }
    Cow::Owned(encoded.into_bytes())
}
