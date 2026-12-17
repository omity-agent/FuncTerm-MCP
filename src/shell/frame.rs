use super::{ShellChoice, ShellStartup, drivers, shims};
use crate::foundation::environment::EnvironmentSnapshot;
use anyhow::{Context as _, Result};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
#[derive(Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub(crate) struct ShellFrame {
    pub(crate) choice: ShellChoice,
    id: u32,
}
#[derive(Clone)]
pub(crate) struct ShellRoute {
    pub(crate) frame: ShellFrame,
    pub(crate) cwd: PathBuf,
    pub(crate) continuation: Option<String>,
}
impl ShellFrame {
    pub(crate) const fn root(choice: ShellChoice) -> Self {
        Self { choice, id: 0 }
    }
    pub(crate) fn nested(choice: ShellChoice) -> Self {
        Self {
            choice,
            id: std::process::id(),
        }
    }
    pub(crate) fn from_environment() -> Result<Self> {
        let id = std::env::var(shims::FRAME_ID_ENV)?.parse()?;
        let choice = ShellChoice::from_canonical_name(&std::env::var(shims::CURRENT_SHELL_ENV)?)?;
        Ok(Self { choice, id })
    }
    pub(crate) const fn id(self) -> u32 {
        self.id
    }
    pub(crate) const fn is_root(self) -> bool {
        self.id == 0
    }
    pub(crate) fn workspace(self, tab_root: &Path) -> PathBuf {
        if self.is_root() {
            tab_root.to_path_buf()
        } else {
            tab_root.join("frames").join(self.id.to_string())
        }
    }
    pub(crate) fn startup(
        self,
        cwd: &Path,
        tab_root: &Path,
        load_profile: bool,
        ignore_shell_style: bool,
        environment: EnvironmentSnapshot,
    ) -> Result<ShellStartup> {
        let startup_directory = self.workspace(tab_root).join("startup");
        fs_err::create_dir_all(&startup_directory)?;
        let mut variables = environment.into_variables();
        for (name, value) in [
            (
                shims::CURRENT_SHELL_ENV,
                self.choice.canonical_name().into(),
            ),
            (shims::FRAME_ID_ENV, self.id.to_string().into()),
            (
                shims::LOAD_PROFILE_ENV,
                u8::from(load_profile).to_string().into(),
            ),
            (
                shims::IGNORE_SHELL_STYLE_ENV,
                u8::from(ignore_shell_style).to_string().into(),
            ),
        ] {
            shims::set_environment_value(&mut variables, name, value);
        }
        if ignore_shell_style {
            shims::set_environment_value(&mut variables, shims::NO_COLOR_ENV, "1".into());
        }
        let launch_environment = EnvironmentSnapshot::from_variables(variables);
        let startup = drivers::startup(
            self.choice,
            drivers::StartupContext {
                marker: launch_environment
                    .value(shims::MARKER_ENV)
                    .and_then(std::ffi::OsStr::to_str)
                    .context("missing terminal namespace")?,
                frame_id: self.id,
                cwd,
                startup_directory: &startup_directory,
                load_profile,
                ignore_shell_style,
                environment: &launch_environment,
            },
        )?;
        let mut env = launch_environment.into_variables();
        env.extend(
            startup
                .env
                .into_iter()
                .map(|(name, value)| (OsString::from(name), OsString::from(value))),
        );
        Ok(ShellStartup {
            args: startup.args,
            env,
        })
    }
    pub(crate) const fn route(self, cwd: PathBuf, continuation: Option<String>) -> ShellRoute {
        ShellRoute {
            frame: self,
            cwd,
            continuation,
        }
    }
}
