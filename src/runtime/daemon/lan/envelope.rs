use crate::foundation::{config::Settings, filesystem::StartingDirectory};
use crate::runtime::protocol::{EnvironmentSnapshot, Payload, Request, TabSpec};
use crate::shell::ShellChoice;
use alloc::sync::Arc;
use anyhow::{Result, bail};
use core::fmt::Write as _;
use core::net::IpAddr;
use core::time::Duration;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize)]
pub(super) struct Launch {
    directory: PathBuf,
    shell: ShellChoice,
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

impl Payload {
    #[expect(
        clippy::pattern_type_mismatch,
        reason = "append the device suffix without cloning the response"
    )]
    pub(super) fn qualify(&mut self, target_device: IpAddr) -> Result<()> {
        let id = match self {
            Self::TabCreated { tab_id } | Self::TabClosed { tab_id } => tab_id,
            Self::CommandAccepted {
                command_id,
                view: _,
            } => command_id,
            Self::KeyboardWritten { view: _ } | Self::View(_) => return Ok(()),
            Self::Pong { http_address: _ } | Self::ShutdownComplete => {
                bail!("unexpected daemon control response")
            }
        };
        anyhow::ensure!(!id.contains('@'), "invalid remote ID");

        write!(id, "@{target_device}")?;
        Ok(())
    }
}
