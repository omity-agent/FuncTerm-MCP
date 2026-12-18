use crate::support::{
    ChildGuard, apply_test_environment, create_tab, locked_with_env, run_cli, temp_root,
};
use std::process::{Command, Stdio};
#[test]
fn background_daemon_survives_its_launcher_job() {
    let guard = locked_with_env(&[]);
    let stopped = run_cli(&["daemon", "stop"]);
    assert!(stopped.status.success(), "{stopped:?}");
    let mut command = Command::new(crate::support::exe());
    command
        .args(["daemon", "start"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit());
    apply_test_environment(&mut command, &guard.env());
    let mut launcher = ChildGuard::spawn(&mut command).unwrap();
    let status = launcher.child_mut().wait().unwrap();
    assert!(status.success(), "{status}");
    let tab = create_tab(&temp_root(), "powershell");
    launcher.terminate();
    assert!(crate::support::tab_view(&tab).alive);
    drop(guard);
}
