mod choice;
mod powershell_version;
mod snapshot_system;
#[cfg(windows)]
mod windows_installations;
pub(crate) use self::choice::ShellChoice;
use self::snapshot_system::SnapshotSystem;
use super::shims;
use crate::foundation::environment::EnvironmentSnapshot;
use crate::foundation::privileges::ShellIdentity;
use anyhow::{Context as _, Result};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
pub(super) fn select_available_executable(
    choice: ShellChoice,
    candidates: &[String],
    environment: &EnvironmentSnapshot,
    cwd: &Path,
    identity: &ShellIdentity,
) -> Result<PathBuf> {
    let inherited_shim = environment.value(shims::SHIM_DIR_ENV);
    let configured = candidates.iter().map(OsString::from);
    #[cfg(windows)]
    let lookup_names = configured.chain(
        (choice == ShellChoice::PowerShell)
            .then(|| windows_installations::discover(candidates, environment))
            .into_iter()
            .flatten(),
    );
    #[cfg(not(windows))]
    let lookup_names = configured;
    let mut matches = lookup_names
        .flat_map(|candidate| {
            which::WhichConfig::new_with_sys(SnapshotSystem::new(environment, cwd))
                .binary_name(candidate.clone())
                .all_results()
                .inspect_err(|error| {
                    tracing::debug!(?candidate, %error, "executable lookup failed");
                })
                .into_iter()
                .flatten()
        })
        .filter(|path| match is_inherited_shim(path, inherited_shim) {
            Ok(rejected) => !rejected,
            Err(error) => {
                tracing::debug!(?path, %error, "executable inspection failed");
                false
            }
        });
    if choice == ShellChoice::PowerShell {
        return powershell_version::select(matches, cwd, environment, identity);
    }
    matches.next().with_context(|| {
        format!(
            "none of the configured shell executables are available: {}",
            candidates.join(", ")
        )
    })
}
fn is_inherited_shim(path: &Path, inherited_shim: Option<&OsStr>) -> Result<bool> {
    #[cfg(windows)]
    if let Some(parent) = path.parent() {
        let entrypoint = parent.join(crate::foundation::contract::EXECUTABLE_NAME);
        if entrypoint.try_exists()? && same_file::is_same_file(path, &entrypoint)? {
            return Ok(true);
        }
    }
    if same_file(
        path,
        &std::env::current_exe().context("failed to resolve current executable")?,
    ) {
        return Ok(true);
    }
    let Some(shim_dir) = inherited_shim else {
        return Ok(false);
    };
    let Some(parent) = path.parent() else {
        return Ok(false);
    };
    let configured_shim = Path::new(shim_dir);
    Ok(shims::path_equals(parent, configured_shim) || same_file(parent, configured_shim))
}
fn same_file(left: &Path, right: &Path) -> bool {
    let Ok(left_path) = left.canonicalize() else {
        return false;
    };
    let Ok(right_path) = right.canonicalize() else {
        return false;
    };
    left_path == right_path
}
