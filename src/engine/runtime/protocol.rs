use crate::shell::ShellChoice;
mod media;
use core::num::NonZeroUsize;
use core::time::Duration;
pub(crate) use media::{Attachment, Picture, Protocol, Raster, RichText};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
mod emission;
pub(crate) mod format;
mod kind;
mod presentation;
pub(crate) mod time_consumption;
mod tokenization;
pub(crate) use crate::foundation::RequestRejected;
pub(crate) use crate::foundation::environment::{EnvironmentSnapshot, environment_name_equals};
pub(crate) use emission::{CommandOutput, OutputPresentation};
pub(crate) use presentation::{CommandPresentation, ShellPresentation};
pub(crate) use tokenization::{OutputTokenizer, OutputTokens};
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize, strum :: EnumDiscriminants)]
#[strum_discriminants(name(RequestKind), derive(strum::Display))]
#[strum_discriminants(strum(serialize_all = "kebab-case"))]
pub(crate) enum Request {
    Ping,
    Shutdown,
    NewTab {
        starting_directory: PathBuf,
        starting_shell: ShellChoice,
        load_profile: bool,
        elevated: bool,
        environment: EnvironmentSnapshot,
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
    Rejected {
        message: String,
        processing: Option<time_consumption::ProcessingTime>,
    },
    Failed {
        processing: Option<time_consumption::ProcessingTime>,
    },
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize, strum :: EnumDiscriminants)]
#[strum_discriminants(name(PayloadKind), derive(strum::Display))]
#[strum_discriminants(strum(serialize_all = "kebab-case"))]
pub(crate) enum Payload {
    Pong,
    ShutdownComplete,
    TabCreated {
        tab_id: String,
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
    CommandFailed,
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
pub(crate) struct CommandView {
    pub(crate) output: CommandOutput,
    pub(crate) total_output_tokens: usize,
    pub(crate) exit_code: Option<i32>,
    pub(crate) time_consumption: Duration,
    pub(crate) finished: bool,
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) struct CommandSnapshot {
    pub(crate) title: String,
    pub(crate) command: CommandView,
    pub(crate) note: String,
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
impl Request {
    pub(crate) fn new_tab(
        directory: Option<&std::path::Path>,
        starting_shell: ShellChoice,
        load_profile: bool,
        elevated: bool,
    ) -> anyhow::Result<Self> {
        let environment = EnvironmentSnapshot::capture();
        let starting_directory = environment.starting_directory(directory)?;
        Ok(Self::NewTab {
            starting_directory,
            starting_shell,
            load_profile,
            elevated,
            environment,
        })
    }
}
