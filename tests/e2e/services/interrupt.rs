use crate::support::{
    assert_powershell_primary_prompt, complete_command, create_tab, locked, manual_write,
    parse_command_id, parse_command_result, required_executable, run, temp_root,
    wait_for_completion, wait_for_stdout,
};
use core::time::Duration;
use functerm::shell::quote;
const PROBE_READY: &str = "FUNCTERM_CTRL_C_READY";
#[test]
fn ctrl_c_stops_native_process_and_returns_to_usable_shell() {
    let _guard = locked();
    let tab = create_tab(&temp_root(), "powershell");
    let accepted = run(&tab, &probe_command(), 0.0);
    let command_id = parse_command_id(&accepted);
    let pending = parse_command_result(&accepted);
    assert!(!pending.finished, "native probe should still be running");
    wait_for_stdout(&command_id, PROBE_READY, Duration::from_secs(5));
    let written = manual_write(&tab, &[3], 0.0);
    assert!(written.status.success(), "{written:?}");
    let interrupted = wait_for_completion(&accepted);
    assert_eq!(interrupted.exit_code, Some(130_i32), "{interrupted:?}");
    let follow_up = complete_command(&tab, "Write-Output 'FUNCTERM_CTRL_C_RECOVERED'");
    follow_up.assert_output(0, "FUNCTERM_CTRL_C_RECOVERED");
    let query = crate::support::tab_view(&tab);
    assert_powershell_primary_prompt(&query);
}
fn probe_command() -> String {
    let executable = required_executable(&["python3", "python"]);
    let script = format!("import time; print('{PROBE_READY}', flush=True); time.sleep(60)");
    format!(
        "& {} -c {}",
        quote::powershell_path(&executable).unwrap(),
        quote::powershell_string(&script)
    )
}
#[test]
fn caught_interrupt_preserves_reported_failure() {
    let (_guard, tab) = crate::support::session("python");
    let accepted = run(
        &tab,
        "import time\ntry:\n    print('HANDLER_READY', flush=True)\n    time.sleep(30)\nexcept KeyboardInterrupt:\n    raise RuntimeError('handled interrupt')",
        0.0,
    );
    wait_for_stdout(
        &parse_command_id(&accepted),
        "HANDLER_READY",
        Duration::from_secs(10),
    );
    assert!(manual_write(&tab, &[3], 0.0).status.success());
    let result = wait_for_completion(&accepted);
    assert!(
        result.stderr.contains("RuntimeError: handled interrupt"),
        "{result:?}"
    );
    assert_eq!(result.exit_code, Some(1_i32), "{result:?}");
}
