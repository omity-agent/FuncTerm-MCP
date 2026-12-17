use crate::foundation::config::Settings;
use crate::foundation::environment::EnvironmentSnapshot;
use crate::foundation::privileges::ShellIdentity;
mod drivers;
mod executable;
pub(crate) mod frame;
pub mod quote;
pub(crate) mod shims;
mod wrappers;
pub(crate) use crate::foundation::environment::ShellStartup;
use alloc::borrow::Cow;
use anyhow::{Context as _, Result};
pub(crate) use executable::ShellChoice;
use std::path::Path;
impl ShellChoice {
    pub(crate) fn executable_path(
        self,
        settings: &Settings,
        environment: &EnvironmentSnapshot,
        cwd: &Path,
        identity: &ShellIdentity,
    ) -> Result<std::path::PathBuf> {
        executable::select_available_executable(
            self,
            self.executable_candidates(settings),
            environment,
            cwd,
            identity,
        )
    }
    pub(crate) fn dispatch_wakeup(self, directory: &Path) -> Result<Option<String>> {
        drivers::dispatch_wakeup(self, directory)
    }
    pub(crate) const fn supports_separated_output(self) -> bool {
        !matches!(self, Self::NuShell)
    }
    pub(crate) fn keyboard_bytes(self, bytes: &[u8]) -> Cow<'_, [u8]> {
        drivers::keyboard_bytes(self, bytes)
    }
    pub(crate) fn command_source(self, source: &str) -> String {
        drivers::command_source(self, source)
    }
    pub(crate) fn from_canonical_name(value: &str) -> Result<Self> {
        let parsed = value
            .parse::<Self>()
            .map_err(|error| anyhow::anyhow!("unknown shell: {error}"));
        parsed.with_context(|| {
            format!(
                "unsupported shell `{value}`; supported shells are {}",
                <Self as strum::VariantNames>::VARIANTS.join(", ")
            )
        })
    }
    pub(crate) fn from_shim_name(value: &str) -> Option<Self> {
        drivers::from_shim_name(value)
    }
    pub(crate) const fn all() -> &'static [Self] {
        <Self as strum::VariantArray>::VARIANTS
    }
    pub(crate) fn interactive_arguments(self, arguments: &[std::ffi::OsString]) -> bool {
        drivers::interactive_arguments(self, arguments)
    }
}
