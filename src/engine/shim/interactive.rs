use super::{exit_code, routing, spawning};
use crate::engine::command_state::{Request, exchange};
use crate::runtime::protocol::{EnvironmentSnapshot, environment_name_equals};
use crate::shell::frame::ShellFrame;
use crate::shell::{ShellChoice, shims};
use anyhow::{Context as _, Result};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
pub(super) fn run(choice: ShellChoice, arguments: &[OsString]) -> Result<i32> {
    let frame = ShellFrame::nested(choice);
    let tab_root =
        PathBuf::from(std::env::var_os(shims::SESSION_ROOT_ENV).context("missing Tab workspace")?);
    let cwd = std::env::current_dir().context("failed to read current directory")?;
    let command_id = active_command_id()?;
    let workspace = create_workspace(frame, &tab_root)?;
    let mut variables = EnvironmentSnapshot::capture().into_variables();
    variables.retain(|pair| {
        ![shims::COMMAND_ID_ENV, shims::COMMAND_DIRECTORY_ENV]
            .iter()
            .any(|name| environment_name_equals(&pair.0, name))
    });
    let startup = frame.startup(
        &cwd,
        &tab_root,
        routing::load_profile(arguments)?,
        routing::ignore_shell_style()?,
        EnvironmentSnapshot::from_variables(variables),
    )?;
    exchange(&Request::Enter {
        child: frame,
        cwd,
        command: command_id,
    })?;
    let status = spawning::spawn_shell(choice, startup)
        .and_then(|mut child| child.wait().context("failed to wait for nested shell"));
    exchange(&Request::Leave { child: frame })?;
    if let Err(error) = workspace.close() {
        tracing::error!("could not remove exited shell workspace");
        tracing::debug!(%error, "nested shell workspace cleanup failure");
    }
    Ok(exit_code(status?))
}
fn create_workspace(frame: ShellFrame, tab_root: &Path) -> Result<tempfile::TempDir> {
    let workspace = frame.workspace(tab_root);
    let parent = workspace
        .parent()
        .context("missing nested shell parent directory")?;
    fs_err::create_dir_all(parent)?;
    tempfile::Builder::new()
        .prefix(&frame.id().to_string())
        .rand_bytes(0)
        .tempdir_in(parent)
        .context("failed to create nested shell workspace")
}
fn active_command_id() -> Result<Option<String>> {
    let Some(value) = std::env::var_os(shims::COMMAND_ID_ENV) else {
        return Ok(None);
    };
    let command_id = value
        .into_string()
        .map_err(|_value| anyhow::anyhow!("command id is not UTF-8"))?;
    Ok(Some(command_id))
}
