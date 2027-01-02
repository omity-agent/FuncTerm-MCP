use crate::foundation::contract::{STDERR_FILE, STDOUT_FILE};
use anyhow::Result;

use fs_err as fs;
use std::path::{Path, PathBuf};
pub(in crate::session) struct CommandRecord {
    pub(in crate::session) directory: PathBuf,
    pub(in crate::session) stdout: PathBuf,
    pub(in crate::session) stderr: PathBuf,
    pub(in crate::session) fences: crate::terminal::CommandFences,
    pub(in crate::session) id: String,
    pub(in crate::session) released: tokio_util::sync::CancellationToken,
}
pub(in crate::session) fn create_record(
    command_root: &Path,
    command_id: String,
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
        fences: crate::terminal::CommandFences::new(),
        id: command_id,
        released: tokio_util::sync::CancellationToken::new(),
        directory: command_dir,
    })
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
