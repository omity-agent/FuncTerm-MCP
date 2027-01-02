use crate::foundation::{config::Settings, filesystem::StartingDirectory};
use crate::runtime::protocol::{EnvironmentSnapshot, Request, TabSpec};
use crate::shell::ShellChoice;
use alloc::sync::Arc;
use anyhow::{Result, bail};
use core::time::Duration;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize)]
pub(super) struct Launch {
    directory: PathBuf,
    shell: Option<ShellChoice>,
    load_profile: bool,
    elevated: bool,
}

impl From<TabSpec> for Launch {
    fn from(spec: TabSpec) -> Self {
        Self {
            directory: spec.starting_directory.input,
            shell: spec.starting_shell,
            load_profile: spec.load_profile,
            elevated: spec.elevated,
        }
    }
}

impl Request<Launch> {
    #[expect(
        clippy::pattern_type_mismatch,
        reason = "apply the output policy in place without moving the command"
    )]
    pub(super) fn receive(mut self, settings: &Settings) -> Result<Request> {
        let http = &settings.mcp.http;
        if let Self::Run {
            separate_output,
            tab_id: _,
            command: _,
            wait_timeout: _,
        } = &mut self
            && let Some(mode) = http.output_mode
        {
            *separate_output = mode.separate_output();
        }
        self.map_tab(|launch| {
            Ok(TabSpec {
                starting_directory: StartingDirectory::capture(Some(&launch.directory))?,
                environment: Arc::new(EnvironmentSnapshot::capture()),
                starting_shell: launch.shell,
                load_profile: launch.load_profile && settings.shell.load_profile,
                elevated: http.fix_privilege.map_or(
                    launch.elevated,
                    crate::foundation::config::FixPrivilege::elevated,
                ),
            })
        })
    }
}

impl<T> Request<T> {
    pub(super) fn map_tab<U>(self, convert: impl FnOnce(T) -> Result<U>) -> Result<Request<U>> {
        Ok(match self {
            Self::Ping { require_offline: _ } | Self::Shutdown => {
                bail!("daemon control is local only")
            }
            Self::NewTab {
                target_device: Some(_),
                spec: _,
            } => bail!("cannot relay a tab request"),
            Self::NewTab {
                target_device: None,
                spec,
            } => Request::NewTab {
                target_device: None,
                spec: convert(spec)?,
            },
            Self::Close { tab_id } => Request::Close { tab_id },
            Self::Run {
                tab_id,
                command,
                separate_output,
                wait_timeout,
            } => Request::Run {
                tab_id,
                command,
                separate_output,
                wait_timeout,
            },
            Self::View {
                id,
                wait_timeout,
                start_token,
            } => Request::View {
                id,
                wait_timeout,
                start_token,
            },
            Self::ManualWrite {
                tab_id,
                input,
                wait_timeout,
            } => Request::ManualWrite {
                tab_id,
                input,
                wait_timeout,
            },
        })
    }
}

impl Request {
    pub(super) const fn wait_budget(&self) -> Duration {
        match *self {
            Self::Run {
                wait_timeout,
                tab_id: _,
                command: _,
                separate_output: _,
            }
            | Self::View {
                wait_timeout,
                id: _,
                start_token: _,
            }
            | Self::ManualWrite {
                wait_timeout,
                tab_id: _,
                input: _,
            } => wait_timeout,
            Self::NewTab {
                target_device: _,
                spec: _,
            }
            | Self::Close { tab_id: _ }
            | Self::Ping { require_offline: _ }
            | Self::Shutdown => Duration::ZERO,
        }
    }
}
