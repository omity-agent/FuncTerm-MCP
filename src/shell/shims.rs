use crate::foundation::config::DAEMON_SERVICE_NAME_ENV;
use crate::foundation::contract::HELPER_EXECUTABLE_ENV;
use crate::foundation::environment::environment_name_equals;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
mod variables;
pub(crate) use variables::environment;
mod installation;
pub(crate) use installation::Installation;
pub(crate) fn bash_executable(directory: &Path) -> PathBuf {
    directory.join(if cfg!(windows) { "bash.exe" } else { "bash" })
}
#[cfg(windows)]
pub(crate) const BASH_SESSION: &str = "--functerm-session";
pub(crate) const CURRENT_SHELL_ENV: &str = "FUNCTERM_CURRENT_SHELL";
pub(crate) const FRAME_ID_ENV: &str = "FUNCTERM_FRAME_ID";
pub(crate) const CONTROL_ENV: &str = "FUNCTERM_CONTROL";
pub(crate) const MARKER_ENV: &str = "FUNCTERM_MARKER";
pub(crate) const KEY_ENV: &str = "FUNCTERM_KEY";
pub(crate) const IGNORE_SHELL_STYLE_ENV: &str = "FUNCTERM_IGNORE_SHELL_STYLE";
pub(crate) const LOAD_PROFILE_ENV: &str = "FUNCTERM_LOAD_PROFILE";
pub(crate) const NO_COLOR_ENV: &str = "NO_COLOR";
pub(crate) const PATH_ENV: &str = "PATH";
pub(crate) const SESSION_ROOT_ENV: &str = "FUNCTERM_SESSION_ROOT";
pub(crate) const SHIM_DIR_ENV: &str = "FUNCTERM_SHIM_DIR";
pub(crate) const TAB_ID_ENV: &str = "FUNCTERM_TAB_ID";
pub(crate) const HOST_SERVICE_ENV: &str = "FUNCTERM_HOST_SERVICE";
pub(crate) const PROTECTED_ENVIRONMENT_NAMES: [&str; 19] = [
    HOST_SERVICE_ENV,
    TAB_ID_ENV,
    DAEMON_SERVICE_NAME_ENV,
    SHIM_DIR_ENV,
    SESSION_ROOT_ENV,
    FRAME_ID_ENV,
    CONTROL_ENV,
    KEY_ENV,
    MARKER_ENV,
    HELPER_EXECUTABLE_ENV,
    CURRENT_SHELL_ENV,
    IGNORE_SHELL_STYLE_ENV,
    LOAD_PROFILE_ENV,
    "FUNCTERM_REAL_POWERSHELL",
    "FUNCTERM_REAL_NUSHELL",
    "FUNCTERM_REAL_ZSH",
    "FUNCTERM_REAL_CMD",
    "FUNCTERM_REAL_BUN",
    "FUNCTERM_REAL_PYTHON",
];
pub(crate) use crate::foundation::contract::{COMMAND_DIRECTORY_ENV, COMMAND_ID_ENV};
pub(super) fn set_environment_value(
    variables: &mut Vec<(OsString, OsString)>,
    name: &str,
    value: OsString,
) {
    variables.retain(|pair| !environment_name_equals(&pair.0, name));
    variables.push((name.into(), value));
}
pub(super) fn protected_environment_names() -> impl Iterator<Item = &'static str> {
    PROTECTED_ENVIRONMENT_NAMES
        .into_iter()
        .chain([COMMAND_ID_ENV, COMMAND_DIRECTORY_ENV])
}
pub(super) fn path_equals(left: &Path, right: &Path) -> bool {
    if cfg!(windows) {
        left.as_os_str().eq_ignore_ascii_case(right.as_os_str())
    } else {
        left.as_os_str() == right.as_os_str()
    }
}
