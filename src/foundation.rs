pub(crate) mod config;
pub(crate) mod contract;
pub(crate) mod environment;
pub(crate) mod filesystem;
pub(crate) mod privileges;
pub(crate) mod workspace;
#[cfg(unix)]
mod workspace_acl;
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub(crate) struct RequestRejected(pub(crate) String);
impl RequestRejected {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}
