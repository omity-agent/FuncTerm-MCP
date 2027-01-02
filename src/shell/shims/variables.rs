use super::{
    PATH_ENV, SESSION_ROOT_ENV, SHIM_DIR_ENV, bash_executable, path_equals,
    protected_environment_names,
};
use crate::foundation::config::{DAEMON_SERVICE_NAME_ENV, Settings};
use crate::foundation::contract::HELPER_EXECUTABLE_ENV;
use crate::foundation::environment::{EnvironmentSnapshot, environment_name_equals};
use crate::foundation::privileges::ShellIdentity;
use crate::shell::ShellChoice;
use alloc::sync::Arc;
use anyhow::{Context as _, Result};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
pub(crate) struct ManagedEnvironment {
    pub(crate) variables: Vec<(OsString, OsString)>,
    pub(crate) executable: PathBuf,
}
pub(crate) fn environment(
    settings: &Settings,
    session_root: &Path,
    shim_dir: &Path,
    current_shell: ShellChoice,
    inherited: Arc<EnvironmentSnapshot>,
    cwd: &Path,
    identity: &ShellIdentity,
) -> Result<ManagedEnvironment> {
    let started = std::time::Instant::now();
    let resolve = |choice: ShellChoice| -> Result<PathBuf> {
        let Some(candidates) = choice.executable_candidates(settings) else {
            return Ok(bash_executable(shim_dir));
        };
        crate::shell::executable::select_available_executable(
            choice, candidates, &inherited, cwd, identity,
        )
    };
    let executable = resolve(current_shell).context(
        crate::runtime::protocol::RuntimeFailure::Unavailable(current_shell),
    )?;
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
        let Some(name) = shell.external_env_name() else {
            continue;
        };
        let resolved = if shell == current_shell {
            Ok(executable.clone())
        } else {
            resolve(shell)
        };
        if let Ok(resolved_path) = resolved {
            env.push((OsString::from(name), resolved_path.into_os_string()));
        }
    }
    let mut inherited_env = Arc::unwrap_or_clone(inherited).into_variables();
    inherited_env.retain(|pair| !is_managed_name(&pair.0));
    inherited_env.extend(env);
    tracing::debug!("FTTIME resolve {}", started.elapsed().as_micros());
    Ok(ManagedEnvironment {
        variables: inherited_env,
        executable,
    })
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
