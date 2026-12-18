mod drivers;
mod executable;
pub(crate) mod frame;
pub mod quote;
pub(crate) mod shims;
mod wrappers;
use crate::foundation::config::Settings;
pub(crate) use crate::foundation::environment::ShellStartup;
use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};
#[derive(
    Clone,
    Copy,
    Debug,
    Deserialize,
    PartialEq,
    Eq,
    Serialize,
    strum::EnumString,
    strum::IntoStaticStr,
    schemars::JsonSchema,
    strum::VariantArray,
    strum::VariantNames,
)]
#[strum(serialize_all = "lowercase")]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub(crate) enum ShellChoice {
    PowerShell,
    Bash,
    #[serde(rename = "nu")]
    #[strum(serialize = "nu")]
    NuShell,
    Zsh,
    Cmd,
    Bun,
    Python,
}
impl ShellChoice {
    pub(crate) fn canonical_name(self) -> &'static str {
        self.into()
    }
    pub(crate) const fn display_name(self) -> &'static str {
        match self {
            Self::PowerShell => "PowerShell",
            Self::Bash => "Bash",
            Self::NuShell => "NuShell",
            Self::Zsh => "Zsh",
            Self::Cmd => "Windows CMD",
            Self::Bun => "Bun",
            Self::Python => "Python",
        }
    }
    pub(crate) const fn shim_env_name(self) -> &'static str {
        match self {
            Self::PowerShell => "FUNCTERM_REAL_POWERSHELL",
            Self::Bash => "FUNCTERM_REAL_BASH",
            Self::NuShell => "FUNCTERM_REAL_NUSHELL",
            Self::Zsh => "FUNCTERM_REAL_ZSH",
            Self::Cmd => "FUNCTERM_REAL_CMD",
            Self::Bun => "FUNCTERM_REAL_BUN",
            Self::Python => "FUNCTERM_REAL_PYTHON",
        }
    }
    pub(crate) const fn shim_executable_names(self) -> &'static [&'static str] {
        match self {
            Self::PowerShell => &[
                "pwsh",
                "pwsh.exe",
                "powershell",
                "powershell.exe",
                "powershell_core",
                "windows_powershell",
            ],
            Self::Bash => &["bash", "bash.exe"],
            Self::NuShell => &["nu", "nu.exe", "nushell", "nushell.exe"],
            Self::Zsh => &["zsh"],
            Self::Cmd => &["cmd", "cmd.exe"],
            Self::Bun => &["bun", "bun.exe"],
            Self::Python => &[
                "python",
                "python.exe",
                "python3",
                "python3.exe",
                "pypy3",
                "pypy3.exe",
            ],
        }
    }
    pub(crate) fn executable_candidates(self, settings: &Settings) -> Option<&[String]> {
        let executables = &settings.shell.executables;
        Some(match self {
            Self::PowerShell => &executables.powershell,
            #[cfg(unix)]
            Self::Bash => &executables.bash,
            #[cfg(windows)]
            Self::Bash => return None,
            Self::NuShell => &executables.nushell,
            Self::Zsh => &executables.zsh,
            Self::Cmd => &executables.cmd,
            Self::Bun => &executables.bun,
            Self::Python => &executables.python,
        })
    }
    pub(crate) const fn supports_separated_output(self) -> bool {
        !matches!(self, Self::NuShell)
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
    pub(crate) const fn all() -> &'static [Self] {
        <Self as strum::VariantArray>::VARIANTS
    }
}
