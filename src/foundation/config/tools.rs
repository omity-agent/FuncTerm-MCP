use super::{FixPrivilege, OutputMode, WaitTimeoutSettings};
use alloc::{collections::BTreeMap, sync::Arc};
use anyhow::{Result, ensure};
use serde::Deserialize;
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct McpSettings {
    pub(crate) wait_timeout: WaitTimeoutSettings,
    pub(crate) single_parameter_run: bool,
    pub(crate) http: HttpSettings,
    pub(crate) tools: Arc<ToolDescriptions>,
}
#[derive(Debug, Deserialize)]
pub(crate) struct ToolDescriptions {
    pub(crate) new_tab: ToolDescription,
    pub(crate) manual_write: ToolDescription,
    pub(crate) run: ToolDescription,
    pub(crate) view: ToolDescription,
}
#[derive(Debug, Deserialize)]
pub(crate) struct ToolDescription {
    pub(crate) description: String,
    pub(crate) parameters: BTreeMap<String, String>,
    pub(crate) items: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) single_parameter: BTreeMap<String, String>,
}
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct HttpSettings {
    pub(crate) bind_address: core::net::SocketAddr,
    pub(crate) path: String,
    pub(crate) allowed_hosts: Vec<String>,
    pub(crate) allowed_origins: Vec<String>,
    pub(crate) max_request_body_bytes: usize,
    pub(crate) fix_privilege: Option<FixPrivilege>,
    pub(crate) output_mode: Option<OutputMode>,
}
impl HttpSettings {
    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            self.path.starts_with('/')
                && !self
                    .path
                    .chars()
                    .any(|character| matches!(character, '?' | '#' | '{' | '}' | '*')),
            "mcp.http.path must be an absolute HTTP path without query, fragment, or route patterns"
        );
        ensure!(
            self.max_request_body_bytes > 0,
            "mcp.http.max_request_body_bytes must be positive"
        );
        Ok(())
    }
}
