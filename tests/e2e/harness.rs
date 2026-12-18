#[path = "harness/command_runner.rs"]
mod command;
#[path = "harness/daemon_process.rs"]
mod daemon;
#[path = "harness/discovery.rs"]
mod executable;
#[path = "harness/response_fields.rs"]
mod parse;
#[path = "harness/child_guard.rs"]
mod process;
#[path = "harness/scratch.rs"]
mod temp;
#[path = "harness/isolation.rs"]
mod test_environment;
pub(crate) use command::run_cli_with_env;
pub(crate) use command::{
    command_view, complete_command, complete_with_output, create_tab, create_tab_with_env, exe,
    manual_write, run, run_cli, run_with_output, tab_view, wait_for_completion, wait_for_stdout,
};
#[cfg(windows)]
pub(crate) use daemon::locked;
pub(crate) use daemon::{TestGuard, locked_with_env};
pub(crate) use executable::required as required_executable;
#[cfg(windows)]
pub(crate) use parse::assert_powershell_primary_prompt;
pub(crate) use parse::parse_tab_created;
pub(crate) use parse::tagged_content;
pub(crate) use parse::{TabView, parse_command_id, parse_command_result, parse_tab_view};
pub(crate) use process::ChildGuard;
pub(crate) use temp::{command_directory, tab_directory, temp_dir, temp_root, wait_for_removal};
pub(crate) use test_environment::apply as apply_test_environment;
pub(crate) const SHELL: &str = if cfg!(windows) { "powershell" } else { "bash" };
pub(crate) struct Timing(String, std::time::Instant);
impl Timing {
    pub(crate) fn start(name: &str) -> Option<Self> {
        std::env::var_os("FUNCTERM_TEST_TIMING")
            .map(|_| Self(name.to_owned(), std::time::Instant::now()))
    }
}
impl Drop for Timing {
    fn drop(&mut self) {
        eprintln!("FTTIME {} {}", self.0, self.1.elapsed().as_micros());
    }
}
