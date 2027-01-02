use super::{RequestKind, RequestRejected};
use crate::shell::ShellChoice;
use core::time::Duration;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) enum Failure {
    Runtime(RuntimeFailure),
    #[serde(untagged)]
    Rejected(String),
}

impl Failure {
    pub(crate) fn capture(error: &anyhow::Error, stage: RuntimeFailure) -> Self {
        if let Some(rejection) = error.downcast_ref::<RequestRejected>() {
            return Self::Rejected(rejection.to_string());
        }
        let fault = RuntimeFailure::classify(error, stage);
        tracing::error!(%fault, "runtime failure");
        tracing::debug!(error = format!("{error:#}"), "runtime failure details");
        Self::Runtime(fault)
    }

    pub(crate) fn into_error(self) -> anyhow::Error {
        match self {
            Self::Rejected(message) => RequestRejected::new(message).into(),
            Self::Runtime(fault) => fault.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize, thiserror::Error)]
pub(crate) enum RuntimeFailure {
    #[error("{} is unavailable: no usable executable was found", .0.display_name())]
    Unavailable(ShellChoice),
    #[error(
        "Could not determine a supported default shell for this account; specify starting_shell"
    )]
    DefaultShell,
    #[error("Could not start {} in the terminal", .0.display_name())]
    Launch(ShellChoice),
    #[error("{} exited during startup with status {}", .0.display_name(), .1)]
    Exited(ShellChoice, i32),
    #[error("The {} terminal closed during startup", .0.display_name())]
    Closed(ShellChoice),
    #[error("{} did not report readiness within {:?}", .0.display_name(), .1)]
    Readiness(ShellChoice, Duration),
    #[error("The shell did not start the command within {0:?}")]
    CommandTimeout(Duration),
    #[error("The terminal failed while processing command output")]
    Capture,
    #[error("The shell stopped responding before command completion")]
    Supervision,
    #[error("Could not deliver input to the terminal")]
    Input,
    #[error("Could not read the requested terminal output")]
    Output,
    #[error("Access denied during {0}")]
    Permission(RequestKind),
    #[error("The daemon failed while handling {0}")]
    Request(RequestKind),
    #[error("Could not establish a connection to the local daemon")]
    Connect,
    #[error("Lost contact with the local daemon during {0}")]
    Transport(RequestKind),
    #[error("Invalid response from the remote daemon")]
    PeerResponse,
    #[error("Failed to prepare the MCP response")]
    Presentation,
}

impl RuntimeFailure {
    pub(crate) fn classify(error: &anyhow::Error, stage: Self) -> Self {
        if let Some(&fault) = error.downcast_ref::<Self>() {
            return fault;
        }
        if let Self::Request(kind) = stage
            && error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|source| source.kind() == std::io::ErrorKind::PermissionDenied)
        {
            return Self::Permission(kind);
        }
        stage
    }
}
