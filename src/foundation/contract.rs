pub(crate) const COMMAND_DIRECTORY_ENV: &str = "FUNCTERM_COMMAND_DIRECTORY";
pub(crate) const COMMAND_ID_ENV: &str = "FUNCTERM_COMMAND_ID";
pub(crate) const COMMAND_SCRIPT_FILE: &str = "command.cmd";
pub(crate) const DISPATCHER_COMMAND: &str = "f";
pub(crate) const EXECUTABLE_NAME: &str = if cfg!(windows) {
    concat!(env!("CARGO_PKG_NAME"), ".exe")
} else {
    env!("CARGO_PKG_NAME")
};
pub(crate) const HELPER_EXECUTABLE_ENV: &str = "FUNCTERM_HELPER_EXECUTABLE";
pub(crate) const NUSHELL_SUBMISSION_FILE: &str = "submission.nu";
pub(crate) const SESSION_COMMANDS_DIRECTORY: &str = "commands";
pub(crate) const STDERR_FILE: &str = "stderr.txt";
pub(crate) const STDOUT_FILE: &str = "stdout.txt";
pub(crate) const TERMINAL_MARKER_CODE: &[u8] = b"9999";
pub(crate) const TERMINAL_MARKER_END: &[u8] = b"end";
pub(crate) const TERMINAL_MARKER_START: &[u8] = b"start";
#[derive(Clone)]
pub(crate) struct CommandReport {
    pub(crate) command_id: String,
    pub(crate) elapsed: Option<core::time::Duration>,
    pub(crate) cwd: String,
    pub(crate) outcome: CommandOutcome,
}
#[derive(Clone, Copy, serde::Deserialize, serde::Serialize)]
pub(crate) enum CommandOutcome {
    Returned { exit_code: i32, shell_exit: bool },
    HandedOff,
}
impl CommandOutcome {
    pub(crate) const fn exit_code(self) -> i32 {
        match self {
            Self::Returned {
                exit_code,
                shell_exit: _,
            } => exit_code,
            Self::HandedOff => 0,
        }
    }
    pub(crate) const fn exits_shell(self) -> bool {
        matches!(
            self,
            Self::Returned {
                exit_code: _,
                shell_exit: true
            }
        )
    }
}
pub(crate) fn window_title_sequence(title: &str) -> anyhow::Result<String> {
    validate_window_title(title)?;
    Ok(format!("\x1b]2;{title}\x1b\\"))
}
pub(crate) fn validate_window_title(title: &str) -> anyhow::Result<()> {
    if title.chars().any(char::is_control) {
        anyhow::bail!("window title must not contain control characters");
    }
    Ok(())
}
pub(crate) fn random_suffix() -> compact_str::CompactString {
    const BASE36: [char; 36] = [
        '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h',
        'i', 'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q', 'r', 's', 't', 'u', 'v', 'w', 'x', 'y', 'z',
    ];
    nanoid::nanoid!(12, &BASE36)
}
