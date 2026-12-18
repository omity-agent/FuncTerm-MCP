use super::ShellChoice;
use crate::foundation::config::{DAEMON_SERVICE_NAME_ENV, Settings};
use crate::foundation::contract::{EXECUTABLE_NAME, HELPER_EXECUTABLE_ENV};
use crate::foundation::environment::{EnvironmentSnapshot, environment_name_equals};
use crate::foundation::privileges::ShellIdentity;
use anyhow::{Context as _, Result};
use fs_err as fs;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
pub(crate) struct ManagedEnvironment {
    pub(crate) variables: Vec<(OsString, OsString)>,
    pub(crate) executable: PathBuf,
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
pub(crate) const PROTECTED_ENVIRONMENT_NAMES: [&str; 20] = [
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
    "FUNCTERM_REAL_BASH",
    "FUNCTERM_REAL_NUSHELL",
    "FUNCTERM_REAL_ZSH",
    "FUNCTERM_REAL_CMD",
    "FUNCTERM_REAL_BUN",
    "FUNCTERM_REAL_PYTHON",
];
pub(crate) use crate::foundation::contract::{COMMAND_DIRECTORY_ENV, COMMAND_ID_ENV};
pub(crate) fn environment(
    settings: &Settings,
    session_root: &Path,
    shim_dir: &Path,
    current_shell: ShellChoice,
    inherited: EnvironmentSnapshot,
    cwd: &Path,
    identity: &ShellIdentity,
) -> Result<ManagedEnvironment> {
    let started = std::time::Instant::now();
    let resolve = |choice: ShellChoice| -> Result<PathBuf> {
        let Some(candidates) = choice.executable_candidates(settings) else {
            return Ok(shim_dir.join(format!(
                "{}{}",
                choice.canonical_name(),
                std::env::consts::EXE_SUFFIX
            )));
        };
        super::executable::select_available_executable(
            choice, candidates, &inherited, cwd, identity,
        )
    };
    let executable = resolve(current_shell)?;
    let current_exe = std::env::current_exe().context("failed to resolve current executable")?;
    let inherited_shim = inherited.value(SHIM_DIR_ENV);
    let path = prepend_path(shim_dir, inherited.value(PATH_ENV), inherited_shim)?;
    let mut env = vec![
        (OsString::from(PATH_ENV), path),
        (
            OsString::from(DAEMON_SERVICE_NAME_ENV),
            OsString::from(&settings.daemon.service_name),
        ),
        (
            OsString::from(SHIM_DIR_ENV),
            shim_dir.as_os_str().to_owned(),
        ),
        (
            OsString::from(SESSION_ROOT_ENV),
            session_root.as_os_str().to_owned(),
        ),
        (
            OsString::from(HELPER_EXECUTABLE_ENV),
            current_exe.into_os_string(),
        ),
    ];
    for &shell in ShellChoice::all() {
        #[cfg(windows)]
        if shell == ShellChoice::Bash {
            continue;
        }
        let resolved = if shell == current_shell {
            Ok(executable.clone())
        } else {
            resolve(shell)
        };
        if let Ok(resolved_path) = resolved {
            env.push((
                OsString::from(shell.shim_env_name()),
                resolved_path.into_os_string(),
            ));
        }
    }
    let mut inherited_env = inherited.into_variables();
    inherited_env.retain(|pair| !is_managed_name(&pair.0));
    inherited_env.extend(env);
    tracing::debug!("FTTIME resolve {}", started.elapsed().as_micros());
    Ok(ManagedEnvironment {
        variables: inherited_env,
        executable,
    })
}
pub(crate) fn ensure_directory(shim_dir: &Path) -> Result<()> {
    fs::create_dir_all(shim_dir)?;
    let current_exe = std::env::current_exe().context("failed to resolve current executable")?;
    let entrypoint = shim_dir.join(EXECUTABLE_NAME);
    #[cfg(windows)]
    crate::foundation::filesystem::copy_once(&current_exe, &entrypoint)?;
    #[cfg(unix)]
    create_executable_alias(&current_exe, &entrypoint, EXECUTABLE_NAME)?;
    for &shell in ShellChoice::all() {
        for alias in shell.shim_executable_names() {
            create_executable_alias(&entrypoint, &shim_dir.join(alias), alias)?;
        }
    }
    Ok(())
}
fn create_executable_alias(current_exe: &Path, alias_path: &Path, alias: &str) -> Result<()> {
    #[cfg(unix)]
    let created = std::os::unix::fs::symlink(current_exe, alias_path);
    #[cfg(windows)]
    let created = std::fs::hard_link(current_exe, alias_path);
    match created {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            anyhow::ensure!(
                same_file::is_same_file(current_exe, alias_path)?,
                "managed executable {alias} does not reference the current executable"
            );
            Ok(())
        }
        Err(error) => {
            Err(error).with_context(|| format!("failed to create executable alias {alias}"))
        }
    }
}
pub(super) fn set_environment_value(
    variables: &mut Vec<(OsString, OsString)>,
    name: &str,
    value: OsString,
) {
    variables.retain(|pair| !environment_name_equals(&pair.0, name));
    variables.push((name.into(), value));
}
fn prepend_path(
    shim_dir: &Path,
    inherited_path: Option<&OsStr>,
    inherited_shim: Option<&OsStr>,
) -> Result<OsString> {
    let mut parts = vec![shim_dir.as_os_str().to_owned()];
    if let Some(path) = inherited_path {
        parts.extend(
            std::env::split_paths(path)
                .filter(|entry| {
                    !inherited_shim.is_some_and(|old| path_equals(entry, Path::new(old)))
                })
                .map(std::path::PathBuf::into_os_string),
        );
    }
    std::env::join_paths(parts).context("failed to join PATH entries")
}
fn is_managed_name(name: &OsStr) -> bool {
    environment_name_equals(name, PATH_ENV)
        || protected_environment_names().any(|expected| environment_name_equals(name, expected))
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
