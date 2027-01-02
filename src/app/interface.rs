use crate::foundation::config::Settings;
use crate::runtime::{
    client,
    protocol::{Request, format::line_terminated},
};
use crate::shell::ShellChoice;
use anyhow::{Context as _, Result};
use clap::{Parser, Subcommand};
use core::num::NonZeroUsize;
use std::path::PathBuf;
#[derive(Parser)]
#[command(version)]
pub(super) struct Args {
    #[command(subcommand)]
    pub(super) command: Option<CliCommand>,
}
#[derive(Subcommand)]
pub(super) enum CliCommand {
    Mcp(super::stdio::Options),
    Daemon {
        #[command(subcommand)]
        command: DaemonCommand,
    },
    NewTab {
        #[arg(long)]
        target_device: Option<String>,
        #[arg(long)]
        starting_directory: Option<PathBuf>,
        #[arg(long,default_value="powershell",value_parser=ShellChoice::from_canonical_name)]
        starting_shell: ShellChoice,
        #[arg(long)]
        no_profile: bool,
        #[arg(long)]
        elevated: bool,
    },
    Close {
        #[arg(long, required_unless_present = "current", conflicts_with = "current")]
        tab_id: Option<String>,
        #[arg(long)]
        current: bool,
    },
    ManualWrite {
        tab_id: String,
        #[arg(long, required_unless_present = "bytes", conflicts_with = "bytes")]
        text: Option<String>,
        #[arg(long, required_unless_present = "text", conflicts_with = "text")]
        bytes: Option<String>,
        #[arg(long, default_value_t = 0.0)]
        wait_timeout: f64,
    },
    Run {
        tab_id: String,
        #[arg(long)]
        command: String,
        #[arg(long, action = clap::ArgAction::Set)]
        separate_output: Option<bool>,
        #[arg(long, default_value_t = 0.0)]
        wait_timeout: f64,
    },
    View {
        id: String,
        #[arg(long, default_value_t = 0.0)]
        wait_timeout: f64,
        #[arg(long, default_value_t = NonZeroUsize::MIN)]
        start_token: NonZeroUsize,
    },
    #[command(hide = true)]
    InternalLaunchDaemon,
    #[command(hide = true)]
    InternalReadGraphic {
        request: String,
    },
    #[command(hide = true)]
    InternalRunDaemon,
    #[cfg(unix)]
    #[command(hide = true)]
    InternalRunShell {
        #[arg(long)]
        uid: u32,
        #[arg(last = true, required = true)]
        command: Vec<std::ffi::OsString>,
    },
    #[cfg(windows)]
    #[command(hide = true)]
    InternalQueryShell {
        #[arg(long)]
        require_ordinary: bool,
        #[arg(last = true, required = true)]
        command: Vec<std::ffi::OsString>,
    },
    #[cfg(windows)]
    #[command(hide = true)]
    InternalPtyHost {
        #[arg(long)]
        rows: u16,
        #[arg(long)]
        cols: u16,
        #[arg(long)]
        starting_directory: PathBuf,
        #[arg(last = true, required = true)]
        command: Vec<std::ffi::OsString>,
    },
    #[cfg(windows)]
    #[command(hide = true)]
    InternalCmdPath {
        #[arg(long)]
        startup_directory: PathBuf,
    },
    #[command(hide = true)]
    InternalClaimCommand,
    #[command(hide = true)]
    InternalWriteDone {
        #[arg(long)]
        command_id: String,
        #[arg(long, allow_negative_numbers = true)]
        exit_code: i32,
        #[arg(long)]
        time_consumption: Option<String>,
        #[arg(long)]
        cwd: String,
        #[arg(long)]
        directory: PathBuf,
        #[command(flatten)]
        options: CompletionOptions,
    },
    #[command(hide = true)]
    InternalReady {
        #[arg(long)]
        stdio: bool,
    },
    #[command(hide = true)]
    InternalEnsureShims {
        #[arg(long)]
        directory: PathBuf,
    },
}
#[derive(Subcommand)]
pub(super) enum DaemonCommand {
    Address,
    Start(RunModeOptions),
    Stop {
        #[arg(long)]
        force: bool,
    },
    Restart {
        #[command(flatten)]
        options: RunModeOptions,
        #[arg(long)]
        force: bool,
    },
}
#[derive(Default, clap::Args)]
pub(super) struct RunModeOptions {
    #[arg(long)]
    offline: bool,
    #[arg(long)]
    single_parameter_run: bool,
}
impl RunModeOptions {
    pub(super) const fn apply(self, settings: &mut Settings) {
        settings.daemon.offline = self.offline;
        settings.mcp.single_parameter_run |= self.single_parameter_run;
    }
}
pub(crate) fn close_target(tab_id: Option<String>) -> Result<String> {
    if let Some(id) = tab_id {
        return Ok(id);
    }
    std::env::var(crate::shell::shims::TAB_ID_ENV)
        .ok()
        .filter(|id| !id.is_empty())
        .context("cannot identify current Tab; run --current inside a FuncTerm Tab")
}
pub(crate) async fn execute(settings: &Settings, request: Request) -> Result<String> {
    let mut connection = client::DaemonClient::connect_or_start(settings).await?;
    Ok(connection.call(request).await?.into_plain_text())
}
pub(super) fn print_result(result: Result<String>) -> Result<()> {
    let text = line_terminated(result?);
    print!("{text}");
    Ok(())
}
#[derive(Clone, Copy, clap::Args, Default)]
pub(crate) struct CompletionOptions {
    #[arg(long)]
    pub(super) replay_output: bool,
    #[arg(long)]
    pub(super) stdio: bool,
    #[arg(long, action = clap::ArgAction::Set, default_value_t = false)]
    pub(super) session_exit: bool,
}
