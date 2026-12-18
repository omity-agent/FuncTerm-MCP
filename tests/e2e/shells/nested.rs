use super::matrix::{
    SHELL_CASES, case_dir, exit_command, nested_launch_command, nested_marker_command,
};
use crate::support::{
    command_directory, complete_command, create_tab, parse_command_id, run, wait_for_completion,
    wait_for_removal,
};
#[test]
fn cli_keeps_nested_launch_result_stable_after_nested_shell_exits() {
    let _guard = crate::support::locked();
    for &(shell, _) in SHELL_CASES {
        let tab = create_tab(&case_dir(shell, "nested start"), shell);
        let output = run(&tab, nested_launch_command(shell), 15.0);
        let id = parse_command_id(&output);
        let launch = wait_for_completion(&output);
        assert_eq!(launch.exit_code, Some(0_i32), "{shell}: {launch:?}");
        let directory = command_directory(&tab, &id);
        assert!(directory.is_dir(), "suspended command lost its workspace");
        match shell {
            "cmd" => assert!(directory.join("command.cmd").is_file()),
            "nu" => assert!(directory.join("submission.nu").is_file()),
            _ => assert!(!directory.join("command.txt").exists()),
        }
        let marker = format!("MCP_PTY_NESTED_{}", shell.to_ascii_uppercase());
        let nested = complete_command(&tab, &nested_marker_command(shell, &marker));
        assert!(nested.stdout.contains(&marker), "{nested:?}");
        if shell == "powershell" {
            let culture = complete_command(&tab, "\"$PSCulture|$PSUICulture\"");
            assert_eq!(culture.stdout.trim(), "en-US|en-US", "{culture:?}");
        }
        let exited = complete_command(&tab, exit_command(shell));
        if shell == "cmd" {
            assert_eq!(exited.exit_code, Some(42_i32));
        }
        let saved = crate::support::command_view(&id);
        assert_eq!(saved.exit_code, Some(0_i32), "{saved:?}");
        let restored = complete_command(&tab, &nested_marker_command(shell, "PARENT_RESTORED"));
        assert_eq!(
            restored.exit_code,
            Some(if shell == "cmd" { 42_i32 } else { 0_i32 }),
            "{restored:?}"
        );
        assert!(restored.stdout.contains("PARENT_RESTORED"), "{restored:?}");
        wait_for_removal(&directory);
    }
}
