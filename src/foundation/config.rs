mod policy;
mod timeouts;
mod tools;
mod transport;
use anyhow::{Context as _, Result, ensure};
use core::num::NonZeroU16;
use core::str::FromStr;
pub(crate) use policy::{FixPrivilege, OutputMode, ResourceAlertSettings};
use serde::Deserialize;
pub(crate) use timeouts::{WaitTimeoutMultiplier, WaitTimeoutSettings, wait_timeout_from_seconds};
pub(crate) use tools::{McpSettings, ToolDescription};
use transport::DaemonSettings;
pub(crate) use transport::IpcSettings;
const SETTINGS: &str = include_str!("../../settings.toml");
pub(crate) const DAEMON_SERVICE_NAME_ENV: &str = "FUNCTERM_DAEMON_SERVICE_NAME";
pub(crate) const MCP_SINGLE_PARAMETER_RUN_ENV: &str = "FUNCTERM_MCP_SINGLE_PARAMETER_RUN";
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Settings {
    pub(crate) daemon: DaemonSettings,
    pub(crate) ipc: IpcSettings,
    pub(crate) diagnostics: Diagnostics,
    pub(crate) terminal: TerminalSettings,
    pub(crate) shell: ShellSettings,
    pub(crate) output: OutputSettings,
    pub(crate) mcp: McpSettings,
}
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Diagnostics {
    pub(crate) filter: String,
    pub(crate) processing_timing: bool,
}
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct TerminalSettings {
    rows: u16,
    cols: u16,
    cell_width: NonZeroU16,
    cell_height: NonZeroU16,
    pub(crate) initial_title: String,
}
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct ShellSettings {
    pub(crate) startup_timeout_seconds: f64,
    pub(crate) load_profile: bool,
    pub(crate) ignore_style: bool,
    pub(crate) executables: Executables,
}
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Executables {
    pub(crate) powershell: Vec<String>,
    #[cfg(unix)]
    pub(crate) bash: Vec<String>,
    pub(crate) nushell: Vec<String>,
    pub(crate) zsh: Vec<String>,
    pub(crate) cmd: Vec<String>,
    pub(crate) bun: Vec<String>,
    pub(crate) python: Vec<String>,
}
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct OutputSettings {
    pub(crate) separate: bool,
    pub(crate) token_encoding: String,
}
pub(crate) fn embedded<T>() -> Result<T>
where
    T: serde::de::DeserializeOwned,
{
    toml::from_str(SETTINGS).context("failed to parse embedded settings")
}
pub(crate) fn load() -> Result<Settings> {
    let mut settings = embedded::<Settings>()?;
    ensure!(
        settings.terminal.rows > 0 && settings.terminal.cols > 0,
        "terminal.rows and terminal.cols must be positive"
    );
    crate::foundation::contract::validate_window_title(&settings.terminal.initial_title)?;
    settings.ipc.validate()?;
    settings.daemon.validate()?;
    settings.daemon.resource_alerts.apply_environment()?;
    apply_parsed_override(
        "FUNCTERM_DIAGNOSTICS_FILTER",
        &mut settings.diagnostics.filter,
    )?;
    apply_parsed_override(DAEMON_SERVICE_NAME_ENV, &mut settings.daemon.service_name)?;
    let mcp = &mut settings.mcp;
    for (name, value) in [
        (
            "FUNCTERM_SHELL_LOAD_PROFILE",
            &mut settings.shell.load_profile,
        ),
        (
            "FUNCTERM_BENCHMARK_PROCESSING_TIMING",
            &mut settings.diagnostics.processing_timing,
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
    apply_parsed_override(
        "FUNCTERM_UNIX_NORMAL_USER",
        &mut settings.daemon.unix_normal_user,
    )?;
    let executables = &mut settings.shell.executables;
    for (name, candidates) in [
        ("FUNCTERM_POWERSHELL", &mut executables.powershell),
        #[cfg(unix)]
        ("FUNCTERM_BASH", &mut executables.bash),
        ("FUNCTERM_NUSHELL", &mut executables.nushell),
        ("FUNCTERM_ZSH", &mut executables.zsh),
        ("FUNCTERM_CMD", &mut executables.cmd),
        ("FUNCTERM_BUN", &mut executables.bun),
        ("FUNCTERM_PYTHON", &mut executables.python),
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
impl TerminalSettings {
    pub(crate) fn pty_size(&self) -> Result<portable_pty::PtySize> {
        Ok(portable_pty::PtySize {
            rows: self.rows,
            cols: self.cols,
            pixel_width: self
                .cols
                .checked_mul(self.cell_width.get())
                .context("terminal width exceeds the PTY pixel range")?,
            pixel_height: self
                .rows
                .checked_mul(self.cell_height.get())
                .context("terminal height exceeds the PTY pixel range")?,
        })
    }
}
