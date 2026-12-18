use super::daemon_spawn::StartupProcess;
use anyhow::{Context as _, Result};
use std::process::Command;
#[cfg(windows)]
pub(super) fn spawn_detached(
    mut command: Command,
    _process_kind: StartupProcess,
) -> Result<std::process::Child> {
    use std::os::windows::process::CommandExt as _;
    let job = current_job_state();
    command
        .creation_flags(windows_creation_flags(job))
        .inherit_handles(false);
    command.spawn().context("CreateProcessW failed")
}
#[cfg(windows)]
pub(super) fn needs_shell_parent_daemon_spawn() -> bool {
    matches!(current_job_state(), JobState::ForbidsBreakaway)
}
#[cfg(windows)]
const fn windows_creation_flags(job: JobState) -> u32 {
    use windows::Win32::System::Threading::{CREATE_BREAKAWAY_FROM_JOB, DETACHED_PROCESS};
    let base = DETACHED_PROCESS.0;
    match job {
        JobState::AllowsBreakaway => base | CREATE_BREAKAWAY_FROM_JOB.0,
        JobState::NotInJob | JobState::ForbidsBreakaway | JobState::Unknown => base,
    }
}
#[cfg(unix)]
pub(super) fn spawn_detached(
    mut command: Command,
    _process_kind: StartupProcess,
) -> Result<std::process::Child> {
    use std::os::unix::process::CommandExt as _;
    command.setsid(true);
    command.spawn().context("failed to spawn detached process")
}
#[cfg(not(any(unix, windows)))]
pub(super) fn spawn_detached(
    mut command: Command,
    _process_kind: StartupProcess,
) -> Result<std::process::Child> {
    command.spawn().context("failed to spawn detached process")
}
#[cfg(windows)]
#[derive(Clone, Copy)]
enum JobState {
    NotInJob,
    AllowsBreakaway,
    ForbidsBreakaway,
    Unknown,
}
#[cfg(windows)]
fn current_job_state() -> JobState {
    use windows::Win32::System::{
        JobObjects::{
            IsProcessInJob, JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            QueryInformationJobObject,
        },
        Threading::GetCurrentProcess,
    };
    use windows::core::BOOL;
    let mut in_job = BOOL::default();
    let process = unsafe { GetCurrentProcess() };
    if unsafe { IsProcessInJob(process, None, &raw mut in_job) }.is_err() {
        return JobState::Unknown;
    }
    if !in_job.as_bool() {
        return JobState::NotInJob;
    }
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    let Ok(size) = u32::try_from(core::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>())
    else {
        return JobState::Unknown;
    };
    if unsafe {
        QueryInformationJobObject(
            None,
            JobObjectExtendedLimitInformation,
            core::ptr::from_mut(&mut limits).cast(),
            size,
            None,
        )
    }
    .is_err()
    {
        return JobState::Unknown;
    }
    let breakaway_flags = JOB_OBJECT_LIMIT_BREAKAWAY_OK | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
    if (limits.BasicLimitInformation.LimitFlags & breakaway_flags).0 == 0 {
        JobState::ForbidsBreakaway
    } else {
        JobState::AllowsBreakaway
    }
}
#[cfg(windows)]
pub(super) fn spawn_with_shell_parent(service_name: &str) -> Result<()> {
    use windows_spawn::{ConsoleMode, ParentProcess, SpawnOptions, Stdio};
    let shell_process = crate::foundation::privileges::desktop_host::open()?;
    let parent = ParentProcess::from_handle(shell_process)?;
    let executable = std::env::current_exe().context("failed to locate current executable")?;
    let mut command = windows_spawn::Command::new(executable);
    command
        .arg(super::daemon_spawn::DAEMON_SUBCOMMAND)
        .env("FUNCTERM_DAEMON_SERVICE_NAME", service_name)
        .env_remove(crate::runtime::daemon::report::READY_STDOUT_ENV)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let options = SpawnOptions::new().parent_process(&parent);
    let _daemon = command
        .console(ConsoleMode::NoConsole)
        .spawn_with(options)
        .context("failed to spawn detached daemon through Windows shell parent")?;
    Ok(())
}
