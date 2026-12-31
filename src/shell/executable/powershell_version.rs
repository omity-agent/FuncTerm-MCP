use crate::foundation::environment::EnvironmentSnapshot;
use crate::foundation::privileges::{ShellIdentity, query_process};
use alloc::sync::Arc;
use anyhow::{Context as _, Result, ensure};
use itertools::Itertools as _;
use semver::Version;
use std::path::{Path, PathBuf};
pub(super) fn select(
    candidates: impl Iterator<Item = PathBuf>,
    cwd: &Path,
    environment: &Arc<EnvironmentSnapshot>,
    identity: &ShellIdentity,
) -> Result<PathBuf> {
    #[cfg(windows)]
    let mut probed = std::collections::HashSet::new();
    let (version, executable) = candidates
        .unique()
        .filter_map(|path| {
            #[cfg(windows)]
            let alias = super::windows_installations::app_alias(&path)
                .inspect_err(|error| tracing::debug!(?path, %error, "cannot identify application alias"))
                .ok()
                .flatten();
            #[cfg(windows)]
            if alias.as_ref().is_some_and(|key| probed.contains(key)) {
                return None;
            }
            let result = probe(&path, cwd, environment, identity)
                .inspect_err(|error| {
                    tracing::debug!(?path, error = %format_args!("{error:#}"), "PowerShell candidate is unusable");
                })
                .ok()?;
            #[cfg(windows)]
            probed.extend(alias);
            Some((result, path))
        })
        .reduce(|best, candidate| {
            if candidate.0.cmp_precedence(&best.0).is_gt() {
                candidate
            } else {
                best
            }
        })
        .context("no PowerShell 7 or newer executable was found")?;
    tracing::debug!(?executable, %version, "selected PowerShell executable");
    Ok(executable)
}
#[cfg(not(windows))]
use query_version as probe;
#[cfg(windows)]
fn probe(
    executable: &Path,
    cwd: &Path,
    environment: &Arc<EnvironmentSnapshot>,
    identity: &ShellIdentity,
) -> Result<Version> {
    use std::sync::{LazyLock, OnceLock};
    type Key = Arc<(PathBuf, PathBuf, Arc<EnvironmentSnapshot>, bool)>;
    type Probe = Arc<OnceLock<Result<Version, String>>>;
    static ACTIVE: LazyLock<dashmap::DashMap<Key, Probe>> = LazyLock::new(dashmap::DashMap::new);
    let key = Arc::new((
        executable.to_owned(),
        cwd.to_owned(),
        Arc::clone(environment),
        identity.needs_normal_host(),
    ));
    let pending = Arc::clone(ACTIVE.entry(Arc::clone(&key)).or_default().value());
    pending
        .get_or_init(|| {
            let result = query_version(executable, cwd, environment, identity);
            ACTIVE.remove(&key);
            result.map_err(|error| format!("{error:#}"))
        })
        .clone()
        .map_err(anyhow::Error::msg)
}
fn query_version(
    executable: &Path,
    cwd: &Path,
    environment: &EnvironmentSnapshot,
    identity: &ShellIdentity,
) -> Result<Version> {
    let output = query_process::query(executable, &["-Version"], cwd, environment, identity)?;
    let text = core::str::from_utf8(&output)?;
    let value = text
        .trim()
        .strip_prefix("PowerShell ")
        .context("unexpected PowerShell version response")?;
    let version = Version::parse(value)?;
    ensure!(
        version.major >= 7,
        "unsupported PowerShell version {version}"
    );
    Ok(version)
}
