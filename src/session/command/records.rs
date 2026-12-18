use crate::foundation::contract::{CommandReport, STDERR_FILE, STDOUT_FILE};
use crate::runtime::protocol::{CommandOutput, CommandSnapshot, CommandView};
use anyhow::Result;
use core::time::Duration;
use fs_err as fs;
use std::path::{Path, PathBuf};
pub(in crate::session) struct CommandRecord {
    pub(in crate::session) directory: PathBuf,
    pub(in crate::session) stdout: PathBuf,
    pub(in crate::session) stderr: PathBuf,
    marker: String,
    pub(in crate::session) id: String,
    pub(in crate::session) report: std::sync::OnceLock<CommandReport>,
    pub(in crate::session) settled: event_listener::Event,
    pub(in crate::session) released: tokio_util::sync::CancellationToken,
}
pub(in crate::session) fn create_record(
    command_root: &Path,
    command_id: String,
    marker: &str,
) -> Result<CommandRecord> {
    let command_dir = command_root.join(&command_id);
    match fs::create_dir(&command_dir) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(command_root)?;
            tracing::debug!("recreated missing command root for live tab");
            fs::create_dir(&command_dir)?;
        }
        result => result?,
    }
    Ok(CommandRecord {
        stdout: command_dir.join(STDOUT_FILE),
        stderr: command_dir.join(STDERR_FILE),
        marker: marker.to_owned(),
        id: command_id,
        report: std::sync::OnceLock::new(),
        settled: event_listener::Event::new(),
        released: tokio_util::sync::CancellationToken::new(),
        directory: command_dir,
    })
}
pub(in crate::session) fn command_snapshot(
    observed_time_consumption: Duration,
    title: String,
    output: CommandOutput,
    total_output_tokens: usize,
    report: Option<&CommandReport>,
) -> CommandSnapshot {
    let exit_code = report.map(|result| result.outcome.exit_code());
    let time_consumption = report.map_or(observed_time_consumption, |result| {
        result.elapsed.unwrap_or(observed_time_consumption)
    });
    let note = command_note(&output, "");
    CommandSnapshot {
        title,
        command: CommandView {
            total_output_tokens,
            output,
            exit_code,
            time_consumption,
            finished: report.is_some(),
        },
        note,
    }
}
pub(in crate::session) fn remove_record_directory(record: &CommandRecord) -> Result<()> {
    match fs::remove_dir_all(&record.directory) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}
pub(in crate::session) fn discard_record(record: &CommandRecord) {
    if let Err(error) = remove_record_directory(record) {
        tracing::error!("failed to remove abandoned command record");
        tracing::debug!(error = %error, "abandoned command record cleanup failed");
    }
}
#[expect(
    clippy::pattern_type_mismatch,
    reason = "inspect output buffers without cloning them"
)]
pub(super) fn command_note(output: &CommandOutput, extra: &str) -> String {
    let empty = match output {
        CommandOutput::Separated { stdout, stderr }
            if stdout.text.is_empty() && stderr.text.is_empty() =>
        {
            "No stdout or stderr content was captured."
        }
        CommandOutput::Terminal { output: stream } if stream.text.is_empty() => {
            "No terminal output was captured."
        }
        CommandOutput::Separated {
            stdout: _,
            stderr: _,
        }
        | CommandOutput::Terminal { output: _ } => return extra.to_owned(),
    };
    if extra.is_empty() {
        empty.to_owned()
    } else {
        format!("{extra}\n{empty}")
    }
}
impl CommandRecord {
    pub(in crate::session) fn fence(&self, phase: &str) -> String {
        format!("\x1b]9999;{};{phase};{}\x1b\\", self.marker, self.id)
    }
}
