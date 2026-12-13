use super::PtyProcess;
use super::access_token::normal_parent;
use super::tree_guard::{self, HostedChild, SHELL_JOB_ENV};
use crate::foundation::environment::ShellStartup;
use alloc::sync::Arc;
use anyhow::{Context as _, Result};
use portable_pty::PtySize;
use std::path::Path;
use windows_spawn::{Command, CreationFlags, ParentProcess, SpawnOptions, Stdio};
pub(crate) fn spawn(
    executable: &str,
    startup: ShellStartup,
    starting_directory: &Path,
    size: PtySize,
) -> Result<PtyProcess> {
    let parent = ParentProcess::from_handle(normal_parent()?)?;
    let helper = std::env::current_exe().context("failed to resolve ordinary PTY host")?;
    let mut command = Command::new(helper);
    command
        .args([
            "internal-pty-host",
            "--rows",
            &size.rows.to_string(),
            "--cols",
            &size.cols.to_string(),
            "--starting-directory",
            crate::foundation::filesystem::path_text(
                starting_directory,
                "shell starting directory",
            )?
            .as_str(),
            "--",
            executable,
        ])
        .args(startup.args);
    let environment = startup
        .env
        .into_iter()
        .filter(|entry| !entry.0.as_encoded_bytes().starts_with(b"="));
    command.env_clear().envs(environment).current_dir(
        starting_directory
            .ancestors()
            .last()
            .context("shell starting directory has no root")?,
    );
    let (reader, output) = os_pipe::pipe().context("failed to create ordinary PTY output pipe")?;
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::from_borrowed(&output)?)
        .stderr(Stdio::from_borrowed(&output)?);
    let host_job = Arc::new(tree_guard::create_job()?);
    let shell_job = tree_guard::create_job()?;
    command
        .env_handle(SHELL_JOB_ENV, &shell_job)
        .context("failed to transfer the shell containment Job to its PTY host")?;
    let options = SpawnOptions::new()
        .parent_process(&parent)
        .job(&host_job)
        .creation_flags(CreationFlags::DETACHED_PROCESS);
    let mut child = command
        .spawn_with(options)
        .context("failed to launch ordinary PTY host")?;
    let writer = child
        .stdin
        .take()
        .context("ordinary PTY host has no input pipe")?;
    Ok(PtyProcess {
        child: Box::new(HostedChild::new(child, host_job)),
        reader: Box::new(reader),
        writer: Box::new(writer),
        slave: None,
        master: None,
        tree_killer: Some(tree_guard::job_killer(shell_job)),
    })
}
