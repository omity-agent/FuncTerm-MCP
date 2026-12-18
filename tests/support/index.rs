mod child_guard;
mod cli;
mod discovery;
mod isolation;
mod parse;
mod temp;
pub(crate) use child_guard::ChildGuard;
pub(crate) use cli::{
    command_view, complete_command, complete_with_output, create_tab, create_tab_with_env, exe,
    manual_write, run, run_cli, run_cli_with_env, run_with_output, tab_view, wait_for_completion,
    wait_for_stdout,
};
pub(crate) use discovery::apply as apply_test_environment;
pub(crate) use discovery::required as required_executable;
pub(crate) use isolation::{TestGuard, locked, locked_with_env};
#[cfg(windows)]
pub(crate) use parse::assert_powershell_primary_prompt;
pub(crate) use parse::{
    TabView, parse_command_id, parse_command_result, parse_tab_created, parse_tab_view,
    tagged_content,
};
pub(crate) use temp::{command_directory, tab_directory, temp_dir, temp_root, wait_for_removal};
pub(crate) fn session(shell: &str) -> (TestGuard, String) {
    let guard = locked();
    let tab = create_tab(&temp_dir(shell), shell);
    (guard, tab)
}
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
