mod policy;
mod transport;
pub(crate) use transport::IpcSettings;
mod timeouts;
use alloc::collections::BTreeMap;
use anyhow::{Context as _, Result, ensure};
use core::str::FromStr;
pub(crate) use policy::{FixPrivilege, OutputMode, ResourceAlertSettings};
use serde::Deserialize;
pub(crate) use timeouts::{WaitTimeoutMultiplier, WaitTimeoutSettings, wait_timeout_from_seconds};
const SETTINGS: &str = include_str!("../../settings.toml");
pub(crate) const DAEMON_SERVICE_NAME_ENV: &str = "FUNCTERM_DAEMON_SERVICE_NAME";
pub(crate) const MCP_SINGLE_PARAMETER_RUN_ENV: &str = "FUNCTERM_MCP_SINGLE_PARAMETER_RUN";
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Settings {
    pub(crate) daemon_service_name: String,
    pub(crate) diagnostics_filter: String,
    pub(crate) terminal_rows: u16,
    pub(crate) terminal_cols: u16,
    pub(crate) terminal_cell_width: core::num::NonZeroU16,
    pub(crate) terminal_cell_height: core::num::NonZeroU16,
    pub(crate) terminal_model_title: String,
    pub(crate) shell_startup_timeout_seconds: f64,
    pub(crate) shell_load_profile: bool,
    pub(crate) benchmark: BenchmarkSettings,
    pub(crate) shell_ignore_style: bool,
    pub(crate) command_separate_output: bool,
    pub(crate) output_token_encoding: String,
    pub(crate) unix_normal_user: String,
    pub(crate) powershell: Vec<String>,
    pub(crate) bash: Vec<String>,
    pub(crate) nushell: Vec<String>,
    pub(crate) zsh: Vec<String>,
    pub(crate) cmd: Vec<String>,
    pub(crate) bun: Vec<String>,
    pub(crate) python: Vec<String>,
    pub(crate) resource_alerts: ResourceAlertSettings,
    pub(crate) ipc: IpcSettings,
    pub(crate) mcp: McpSettings,
}
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct BenchmarkSettings {
    pub(crate) processing_timing: bool,
}
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct McpSettings {
    #[serde(flatten)]
    pub(crate) wait_timeout: WaitTimeoutSettings,
    pub(crate) single_parameter_run: bool,
    pub(crate) http: HttpSettings,
    pub(crate) new_tab: ToolDescription,
    pub(crate) manual_write: ToolDescription,
    pub(crate) run: ToolDescription,
    pub(crate) script_run: ToolDescription,
    pub(crate) view: ToolDescription,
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
    fn validate(&self) -> Result<()> {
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
#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct ToolDescription {
    #[serde(default)]
    pub(crate) description: String,
    #[serde(default)]
    pub(crate) parameters: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) item_parameters: BTreeMap<String, String>,
}
pub(crate) fn load() -> Result<Settings> {
    let mut settings =
        toml::from_str::<Settings>(SETTINGS).context("failed to parse embedded settings")?;
    ensure!(
        settings.terminal_rows > 0 && settings.terminal_cols > 0,
        "terminal_rows and terminal_cols must be positive"
    );
    crate::foundation::contract::validate_window_title(&settings.terminal_model_title)?;
    settings.ipc.validate()?;
    settings.resource_alerts.apply_environment()?;
    apply_parsed_override(
        "FUNCTERM_DIAGNOSTICS_FILTER",
        &mut settings.diagnostics_filter,
    )?;
    apply_parsed_override(DAEMON_SERVICE_NAME_ENV, &mut settings.daemon_service_name)?;
    let mcp = &mut settings.mcp;
    for (name, value) in [
        (
            "FUNCTERM_SHELL_LOAD_PROFILE",
            &mut settings.shell_load_profile,
        ),
        (
            "FUNCTERM_BENCHMARK_PROCESSING_TIMING",
            &mut settings.benchmark.processing_timing,
        ),
        (MCP_SINGLE_PARAMETER_RUN_ENV, &mut mcp.single_parameter_run),
    ] {
        apply_parsed_override(name, value)?;
    }
    apply_parsed_override("FUNCTERM_MCP_HTTP_BIND", &mut mcp.http.bind_address)?;
    apply_parsed_override(
        "FUNCTERM_MCP_WAIT_TIMEOUT_DEFAULT",
        &mut mcp.wait_timeout.default_seconds,
    )?;
    mcp.wait_timeout.validate()?;
    mcp.http.validate()?;
    apply_parsed_override("FUNCTERM_UNIX_NORMAL_USER", &mut settings.unix_normal_user)?;
    for (name, candidates) in [
        ("FUNCTERM_POWERSHELL", &mut settings.powershell),
        ("FUNCTERM_BASH", &mut settings.bash),
        ("FUNCTERM_NUSHELL", &mut settings.nushell),
        ("FUNCTERM_ZSH", &mut settings.zsh),
        ("FUNCTERM_CMD", &mut settings.cmd),
        ("FUNCTERM_BUN", &mut settings.bun),
        ("FUNCTERM_PYTHON", &mut settings.python),
    ] {
        apply_list_override(name, candidates);
    }
    Ok(settings)
}
fn apply_parsed_override<T>(name: &str, value: &mut T) -> Result<()>
where
    T: FromStr,
    T::Err: core::error::Error + Send + Sync + 'static,
{
    if let Some(setting) = std::env::var_os(name) {
        *value = setting
            .to_str()
            .with_context(|| format!("{name} is not valid Unicode"))?
            .parse()
            .with_context(|| format!("invalid {name}"))?;
    }
    Ok(())
}
fn apply_list_override(name: &str, value: &mut Vec<String>) {
    if let Ok(override_value) = std::env::var(name) {
        *value = override_value
            .split(';')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect();
    }
}
impl Settings {
    pub(crate) fn pty_size(&self) -> Result<portable_pty::PtySize> {
        Ok(portable_pty::PtySize {
            rows: self.terminal_rows,
            cols: self.terminal_cols,
            pixel_width: self
                .terminal_cols
                .checked_mul(self.terminal_cell_width.get())
                .context("terminal width exceeds the PTY pixel range")?,
            pixel_height: self
                .terminal_rows
                .checked_mul(self.terminal_cell_height.get())
                .context("terminal height exceeds the PTY pixel range")?,
        })
    }
}
