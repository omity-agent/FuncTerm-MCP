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
impl ShellChoice {
    pub(crate) fn startup(self, context: StartupContext<'_>) -> Result<DriverStartup> {
        match self {
            Self::PowerShell => powershell::startup(context),
            #[cfg(unix)]
            Self::Bash => unix_shell::bash_startup(context),
            #[cfg(windows)]
            Self::Bash => Ok(DriverStartup {
                args: vec![super::shims::BASH_SESSION.to_owned()],
                env: Vec::new(),
            }),
            Self::NuShell => nushell::startup(context),
            Self::Zsh => unix_shell::zsh_startup(context),
            Self::Cmd => command_prompt::startup(context),
            Self::Bun => bun::startup(context),
            Self::Python => python::startup(context),
        }
    }
    pub(crate) fn dispatch_wakeup(self, directory: &Path) -> Result<Option<String>> {
        let (mut line, terminator) = match self {
            Self::PowerShell | Self::Bun | Self::Python => return Ok(None),
            Self::Bash if cfg!(windows) => return Ok(None),
            Self::Bash | Self::Zsh => (
                r#"builtin eval -- "$(functerm_dispatch_source "$?")""#.to_owned(),
                '\n',
            ),
            Self::Cmd => (DISPATCHER_COMMAND.to_owned(), '\r'),
            Self::NuShell => (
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
    pub(crate) fn keyboard_bytes(self, bytes: &[u8]) -> Cow<'_, [u8]> {
        match self {
            Self::PowerShell => powershell::keyboard_bytes(bytes),
            #[cfg(windows)]
            Self::Bash => console_keys(bytes),
            #[cfg(unix)]
            Self::Bash => Cow::Borrowed(bytes),
            Self::NuShell | Self::Zsh | Self::Cmd | Self::Bun | Self::Python => {
                Cow::Borrowed(bytes)
            }
        }
    }
    pub(crate) fn command_source(self, source: String) -> String {
        let normalized = if source.contains('\r') {
            source.replace("\r\n", "\n")
        } else {
            source
        };
        if self == Self::Cmd {
            normalized
                .split('\n')
                .map(command_prompt::encode_interactive_line)
                .collect::<Vec<_>>()
                .join("\r\n")
        } else {
            normalized
        }
    }
    pub(crate) fn interactive_arguments(self, arguments: &[OsString]) -> bool {
        match self {
            Self::PowerShell => powershell::interactive_arguments(arguments),
            Self::Bash | Self::Zsh => unix_shell::interactive_arguments(self, arguments),
            Self::NuShell => nushell::interactive_arguments(arguments),
            Self::Cmd => command_prompt::interactive_arguments(arguments),
            Self::Bun => bun::interactive_arguments(arguments),
            Self::Python => python::interactive_arguments(arguments),
        }
    }
    pub(crate) fn from_executable_name(value: &str) -> Option<Self> {
        Self::all().iter().copied().find(|choice| {
            choice
                .shim_executable_names()
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(value))
        })
    }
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
