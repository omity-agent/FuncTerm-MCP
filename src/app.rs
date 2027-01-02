mod help;
mod interface;
mod stdio;
use self::interface::{CliCommand, DaemonCommand, print_result};
use crate::foundation::{
    config::{self, wait_timeout_from_seconds},
    privileges,
};
use crate::runtime::protocol::{EnvironmentSnapshot, KeyboardInput, Request};
use crate::runtime::{bridge, service_control};
use anyhow::{Context as _, Result};
use base64_turbo::STANDARD;
#[tokio::main(flavor = "current_thread")]
pub(crate) async fn run() -> Result<std::process::ExitCode> {
    let args = help::parse()?;
    match args
        .command
        .unwrap_or_else(|| CliCommand::Mcp(stdio::Options::default()))
    {
        CliCommand::InternalEnsureShims { directory } => {
            crate::shell::shims::Installation::default().ensure(&directory)
        }
        CliCommand::InternalReadGraphic { request } => privileges::medium::serve(&request),
        CliCommand::InternalLaunchDaemon => crate::runtime::client::run_daemon_launcher(),
        CliCommand::InternalRunDaemon => crate::runtime::daemon::run(config::load()?).await,
        #[cfg(unix)]
        CliCommand::InternalRunShell { uid, command } => privileges::run_shell(uid, &command),
        #[cfg(windows)]
        CliCommand::InternalQueryShell {
            require_ordinary,
            command,
        } => {
            return privileges::query_process::execute(&command, require_ordinary)
                .map(crate::shim::process_exit);
        }
        #[cfg(windows)]
        CliCommand::InternalPtyHost {
            rows,
            cols,
            starting_directory,
            command,
        } => {
            return privileges::stream_host::run(rows, cols, &starting_directory, command)
                .map(crate::shim::process_exit);
        }
        #[cfg(windows)]
        CliCommand::InternalCmdPath { startup_directory } => {
            print_result(bridge::cmd_search_path(&startup_directory))
        }
        CliCommand::InternalClaimCommand => {
            let receipt = bridge::claim_command()?;
            print!("{receipt}");
            Ok(())
        }
        CliCommand::InternalWriteDone {
            command_id,
            exit_code,
            time_consumption,
            cwd,
            directory,
            options,
        } => bridge::complete(
            &bridge::Request::Finish {
                id: command_id,
                code: exit_code,
                elapsed: time_consumption,
                cwd,
                exit: options.session_exit,
            },
            &directory,
            options.stdio,
            options.replay_output,
        ),
        CliCommand::InternalReady { stdio } => bridge::ready(stdio),
        CliCommand::Mcp(options) => options.run().await,
        CliCommand::Daemon { command } => {
            let mut settings = config::load()?;
            let operation = match command {
                DaemonCommand::Address => {
                    let address = crate::runtime::client::http_address(&settings).await?;
                    println!("{address}");
                    return Ok(std::process::ExitCode::SUCCESS);
                }
                DaemonCommand::Start(options) => {
                    options.apply(&mut settings);
                    service_control::Operation::Start
                }
                DaemonCommand::Stop { force } => service_control::Operation::Stop { force },
                DaemonCommand::Restart { options, force } => {
                    options.apply(&mut settings);
                    service_control::Operation::Restart { force }
                }
            };
            let message = service_control::execute(&settings, operation).await?;
            print_result(Ok(message.to_owned()))
        }
        CliCommand::Close { tab_id, current: _ } => {
            let target = interface::close_target(tab_id)?;
            let settings = config::load()?;
            print_result(interface::execute(&settings, Request::Close { tab_id: target }).await)
        }
        CliCommand::NewTab {
            target_device,
            starting_directory,
            starting_shell,
            no_profile,
            elevated,
        } => {
            let settings = config::load()?;
            let request = Request::new_tab(
                alloc::sync::Arc::new(EnvironmentSnapshot::capture()),
                target_device.as_deref(),
                starting_directory.as_deref(),
                starting_shell.as_deref(),
                settings.shell.load_profile && !no_profile,
                elevated,
            )?;
            print_result(interface::execute(&settings, request).await)
        }
        CliCommand::ManualWrite {
            tab_id,
            text,
            bytes,
            wait_timeout,
        } => {
            let settings = config::load()?;
            let input = match (text, bytes) {
                (Some(input_text), None) => KeyboardInput::Text(input_text),
                (None, Some(encoded)) => KeyboardInput::Bytes(
                    STANDARD
                        .decode(&encoded)
                        .context("invalid bytes keyboard input")?,
                ),
                _ => anyhow::bail!("requires exactly one of --text or --bytes"),
            };
            let request = Request::ManualWrite {
                tab_id,
                input,
                wait_timeout: wait_timeout_from_seconds(wait_timeout)?,
            };
            print_result(interface::execute(&settings, request).await)
        }
        CliCommand::Run {
            tab_id,
            command: shell_command,
            separate_output,
            wait_timeout: wait_timeout_seconds,
        } => {
            let settings = config::load()?;
            let request = Request::Run {
                tab_id,
                command: shell_command,
                separate_output: separate_output.unwrap_or(settings.output.separate),
                wait_timeout: wait_timeout_from_seconds(wait_timeout_seconds)?,
            };
            print_result(interface::execute(&settings, request).await)
        }
        CliCommand::View {
            id,
            wait_timeout: wait_timeout_seconds,
            start_token,
        } => {
            let settings = config::load()?;
            let request = Request::View {
                id,
                wait_timeout: wait_timeout_from_seconds(wait_timeout_seconds)?,
                start_token,
            };
            print_result(interface::execute(&settings, request).await)
        }
    }?;
    Ok(std::process::ExitCode::SUCCESS)
}
