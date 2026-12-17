use super::matrix::{
    SHELL_CASES, case_dir, exit_command, nested_launch_command, nested_marker_command,
};
use crate::support::{
    command_directory, complete_command, create_tab, parse_command_id, parse_command_result, run,
    run_cli, wait_for_completion, wait_for_removal,
};
#[test]
fn cli_keeps_nested_launch_result_stable_after_nested_shell_exits() {
    let _guard = super::matrix::daemon();
    for case in SHELL_CASES {
        let tab = create_tab(&case_dir(case.name, "nested start"), case.name);
        let output = run(&tab.tab_id, nested_launch_command(case.name), 15.0);
        let id = parse_command_id(&output);
        let launch = wait_for_completion(&output);
        assert_eq!(launch.exit_code, Some(0_i32), "{}: {launch:?}", case.name);
        let directory = command_directory(&tab.tab_id, &id);
        assert!(directory.is_dir(), "suspended command lost its workspace");
        match case.name {
            "cmd" => assert!(directory.join("command.cmd").is_file()),
            "nu" => assert!(directory.join("submission.nu").is_file()),
            _ => assert!(!directory.join("command.txt").exists()),
        }
        let marker = format!("MCP_PTY_NESTED_{}", case.name.to_ascii_uppercase());
        let nested = complete_command(&tab.tab_id, &nested_marker_command(case.name, &marker));
        assert!(nested.stdout.contains(&marker), "{nested:?}");
        if case.name == "powershell" {
            let culture = complete_command(&tab.tab_id, "\"$PSCulture|$PSUICulture\"");
            assert_eq!(culture.stdout.trim(), "en-US|en-US", "{culture:?}");
        }
        let exited = complete_command(&tab.tab_id, exit_command(case.name));
        if case.name == "cmd" {
            assert_eq!(exited.exit_code, Some(42_i32));
        }
        let saved = parse_command_result(&run_cli(&["view", &id]));
        assert_eq!(saved.exit_code, Some(0_i32), "{saved:?}");
        let restored = complete_command(
            &tab.tab_id,
            &nested_marker_command(case.name, "PARENT_RESTORED"),
        );
        assert_eq!(
            restored.exit_code,
            Some(if case.name == "cmd" { 42_i32 } else { 0_i32 }),
            "{restored:?}"
        );
        assert!(restored.stdout.contains("PARENT_RESTORED"), "{restored:?}");
        wait_for_removal(&directory);
    }
}
