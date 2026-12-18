use super::matrix::{SHELL_CASES, assert_cwd, assert_shell_query, case_command, case_dir};
use crate::support::{complete_command, create_tab};
use std::fs;
#[test]
fn cli_runs_commands_for_every_supported_shell() {
    let _guard = crate::support::locked();
    for &(shell, expected) in SHELL_CASES {
        let start = case_dir(shell, "start dir");
        let next = case_dir(shell, "next dir");
        let created = create_tab(&start, shell);
        let shell_before = crate::support::tab_view(&created);
        assert_shell_query(&shell_before, &start, shell);
        let command = case_command(shell, &next);
        let result = complete_command(&created, &command);
        result.assert_output(expected, "MCP_PTY_STDOUT");
        let errors = if shell == "nu" {
            &result.stdout
        } else {
            &result.stderr
        };
        assert!(errors.contains("MCP_PTY_STDERR"), "{result:?}");
        assert_ne!(result.time_consumption, "0ns");
        assert_cwd(&result.cwd, &next, shell);
        let shell_after = crate::support::tab_view(&created);
        assert_shell_query(&shell_after, &next, shell);
        super::state::assert_persistent_state(&created, shell);
        if shell == "nu" {
            let marker = "MCP_PTY_NUSHELL_IMPLICIT.txt";
            fs::write(next.join(marker), "implicit output marker").unwrap();
            let implicit = complete_command(&created, &format!("ls | where name == {marker:?}"));
            implicit.assert_output(0, marker);
        }
    }
}
