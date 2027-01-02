use crate::shell::ShellChoice;
use alloc::sync::Arc;
mod failure;
mod media;
pub(crate) use failure::{Failure, RuntimeFailure};
pub(crate) struct Peer {
    pub(crate) address: core::net::SocketAddr,
    pub(crate) instance: String,
}
use crate::foundation::filesystem::StartingDirectory;
use core::{num::NonZeroUsize, time::Duration};
pub(crate) use media::{Attachment, Picture, Protocol, Raster, RichText};
use serde::{Deserialize, Serialize};
pub(crate) mod format;
mod presentation;
pub(crate) mod time_consumption;
pub(crate) use crate::foundation::RequestRejected;
pub(crate) use crate::foundation::environment::{EnvironmentSnapshot, environment_name_equals};
pub(crate) use presentation::{CommandPresentation, ShellPresentation};
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize, strum::EnumDiscriminants)]
#[strum_discriminants(name(RequestKind), derive(strum::Display, Deserialize, Serialize))]
#[strum_discriminants(strum(serialize_all = "kebab-case"))]
pub(crate) enum Request<T = TabSpec> {
    Ping {
        require_offline: bool,
    },
    Shutdown,
    NewTab {
        target_device: Option<core::net::IpAddr>,
        spec: T,
    },
    Close {
        tab_id: String,
    },
    ManualWrite {
        tab_id: String,
        input: KeyboardInput,
        wait_timeout: Duration,
    },
    Run {
        tab_id: String,
        command: String,
        separate_output: bool,
        wait_timeout: Duration,
    },
    View {
        id: String,
        wait_timeout: Duration,
        start_token: NonZeroUsize,
    },
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) enum KeyboardInput {
    Text(String),
    Bytes(#[serde(with = "serde_bytes")] Vec<u8>),
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) enum Response {
    Ok {
        payload: Box<Payload>,
        processing: Option<time_consumption::ProcessingTime>,
    },
    Failed {
        failure: Failure,
        processing: Option<time_consumption::ProcessingTime>,
    },
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize, strum::EnumDiscriminants)]
#[strum_discriminants(name(PayloadKind), derive(strum::Display))]
#[strum_discriminants(strum(serialize_all = "kebab-case"))]
pub(crate) enum Payload {
    Pong {
        http_address: Option<core::net::SocketAddr>,
    },
    ShutdownComplete,
    TabCreated {
        tab_id: String,
        shell_type: ShellChoice,
    },
    TabClosed {
        tab_id: String,
    },
    KeyboardWritten {
        view: ViewResult,
    },
    CommandAccepted {
        command_id: String,
        view: ViewResult,
    },
    View(ViewResult),
}
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) enum EndReason {
    CommandEnded,
    WaitTimeout,
    TabClosed,
    CommandFailed(RuntimeFailure),
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) struct ShellView {
    pub(crate) alive: bool,
    pub(crate) title: String,
    pub(crate) shell_type: ShellChoice,
    pub(crate) cwd: String,
    pub(crate) idle: bool,
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) enum CommandOutput {
    Separated { stdout: RichText, stderr: RichText },
    Terminal { output: RichText },
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) struct CommandView {
    pub(crate) output: CommandOutput,
    pub(crate) total_output_tokens: usize,
    pub(crate) exit_code: Option<i32>,
    pub(crate) time_consumption: Duration,
    pub(crate) finished: bool,
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) enum ViewResult {
    Tab {
        shell: ShellView,
        screen: RichText,
        note: String,
    },
    Command {
        shell: ShellView,
        command: CommandView,
        note: String,
        end_reason: EndReason,
    },
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) struct TabSpec {
    pub(crate) starting_directory: StartingDirectory,
    pub(crate) starting_shell: Option<ShellChoice>,
    pub(crate) load_profile: bool,
    pub(crate) elevated: bool,
    pub(crate) environment: Arc<EnvironmentSnapshot>,
}
fn nonempty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|text| !text.is_empty())
}
impl Request {
    pub(crate) fn new_tab(
        environment: Arc<EnvironmentSnapshot>,
        target_device: Option<&str>,
        directory: Option<&std::path::Path>,
        shell: Option<&str>,
        load_profile: bool,
        elevated: bool,
    ) -> anyhow::Result<Self> {
        let starting_shell = nonempty(shell)
            .map(ShellChoice::from_canonical_name)
            .transpose()
            .map_err(|error| RequestRejected::new(error.to_string()))?;
        let starting_directory = StartingDirectory::capture(directory)?;
        let address = nonempty(target_device)
            .map(str::parse)
            .transpose()
            .map_err(|_error| {
                RequestRejected::new("target_device must be an IPv4 or IPv6 address")
            })?;
        Ok(Self::NewTab {
            target_device: address,
            spec: TabSpec {
                starting_directory,
                starting_shell,
                load_profile,
                elevated,
                environment,
            },
        })
    }
}
use anyhow::{Result, bail};
impl Payload {
    pub(crate) fn ensure_matches(self, request: RequestKind) -> Result<Self> {
        let expected = request.response_kind();
        let actual = PayloadKind::from(&self);
        if actual == expected {
            return Ok(self);
        }
        bail!("daemon returned {actual}, but {request} expects {expected}")
    }
}
impl RequestKind {
    const fn response_kind(self) -> PayloadKind {
        match self {
            Self::Ping => PayloadKind::Pong,
            Self::Shutdown => PayloadKind::ShutdownComplete,
            Self::NewTab => PayloadKind::TabCreated,
            Self::Close => PayloadKind::TabClosed,
            Self::ManualWrite => PayloadKind::KeyboardWritten,
            Self::Run => PayloadKind::CommandAccepted,
            Self::View => PayloadKind::View,
        }
    }
}
