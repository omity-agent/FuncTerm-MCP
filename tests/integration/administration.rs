use crate::support::{
    SHELL, create_tab, locked_with_env, parse_command_result, run, run_cli, run_cli_with_env,
    temp_dir, temp_root,
};
use core::time::Duration;
use named_lock::NamedLock;
use std::thread;
#[test]
fn restart_discards_old_tabs_without_stopping_another_service() {
    let first = locked_with_env(&[]);
    let first_environment = first.env();
    let previous = create_tab(&temp_root(), SHELL);
    let accepted = run(&previous, "echo BEFORE_RESTART", 5.0);
    assert_eq!(parse_command_result(&accepted).exit_code, Some(0_i32));
    let neighbor = locked_with_env(&[]);
    let other = create_tab(&temp_root(), SHELL);
    let restarted = run_cli_with_env(&["daemon", "restart"], &first_environment);
    assert!(restarted.status.success(), "{restarted:?}");
    let unknown = run_cli_with_env(&["view", &previous], &first_environment);
    assert!(!unknown.status.success(), "{unknown:?}");
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("unknown id"));
    assert!(crate::support::tab_view(&other).alive);
    drop(neighbor);
    let fresh = create_tab(&temp_root(), SHELL);
    let result = parse_command_result(&run(&fresh, "echo AFTER_RESTART", 5.0));
    result.assert_output(0, "AFTER_RESTART");
}
#[test]
fn concurrent_starts_share_a_single_background_instance() {
    let guard = locked_with_env(&[]);
    assert_lifecycle("stop", "stopped");
    let workers: [_; 6] = core::array::from_fn(|_| {
        let environment = guard.env();
        thread::spawn(move || run_cli_with_env(&["daemon", "start"], &environment))
    });
    let started = workers
        .into_iter()
        .map(|worker| {
            let output = worker.join().unwrap();
            assert!(output.status.success(), "{output:?}");
            usize::from(String::from_utf8_lossy(&output.stdout).trim() == "daemon started")
        })
        .sum::<usize>();
    assert_eq!(started, 1);
    let cwd = temp_dir("stopped-tab");
    let tab = create_tab(&cwd, SHELL);
    assert!(crate::support::tab_view(&tab).alive);
    assert_lifecycle("start", "already running");
    assert_lifecycle("stop", "stopped");
    fs_err::remove_dir(cwd).unwrap();
    assert_lifecycle("stop", "not running");
    assert_lifecycle("restart", "restarted");
    let restarted = create_tab(&temp_root(), SHELL);
    assert!(crate::support::tab_view(&restarted).alive);
}
#[test]
fn stop_terminates_running_commands_and_allows_automatic_startup() {
    let guard = locked_with_env(&[]);
    let marker = temp_dir("stopped-command").join("unexpected-completion.txt");
    let tab = create_tab(&temp_root(), SHELL);
    #[cfg(windows)]
    let command = format!(
        "Start-Sleep -Seconds 2\nSet-Content -LiteralPath {} -Value UNEXPECTED_COMPLETION",
        functerm::shell::quote::powershell_string(marker.to_str().unwrap()),
    );
    #[cfg(unix)]
    let command = format!(
        "sleep 2\nprintf '%s\\n' UNEXPECTED_COMPLETION > {}",
        functerm::shell::quote::posix_string(marker.to_str().unwrap()),
    );
    let running = parse_command_result(&run(&tab, &command, 0.0));
    assert!(!running.finished);
    let workspace = crate::support::command_directory(&tab, "pending")
        .ancestors()
        .nth(6)
        .unwrap()
        .to_path_buf();
    assert_lifecycle("stop", "stopped");
    assert!(
        !workspace.exists(),
        "daemon workspace remained after shutdown"
    );
    assert_stopped(guard.service_name());
    let stopped = std::time::Instant::now();
    let fresh = create_tab(&temp_root(), SHELL);
    assert!(crate::support::tab_view(&fresh).alive);
    thread::sleep(Duration::from_secs(3).saturating_sub(stopped.elapsed()));
    assert!(
        !marker.try_exists().unwrap(),
        "stopped command continued running"
    );
}
fn assert_lifecycle(command: &str, expected: &str) {
    let output = run_cli(&["daemon", command]);
    assert!(output.status.success(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains(expected),
        "{output:?}"
    );
}
fn assert_stopped(service: &str) {
    let name = format!(
        "functerm-instance-{}",
        blake3::hash(service.as_bytes()).to_hex()
    );
    let lock = NamedLock::create(&name).unwrap();
    let _guard = lock
        .try_lock()
        .unwrap_or_else(|error| panic!("daemon instance lock is still held: {error}"));
}
#[test]
fn pending_profile_allows_other_tabs_to_run_and_is_cancelled_on_stop() {
    let guard = locked_with_env(&[("FUNCTERM_SHELL_LOAD_PROFILE", "true")]);
    let root = temp_root();
    let existing = create_tab(&root, SHELL);
    let startup = root.join("waiting-profile.py");
    let started = root.join("profile-started");
    fs_err::write(
        &startup,
        "import pathlib, time\npathlib.Path('profile-started').touch()\ntime.sleep(40)\n",
    )
    .unwrap();
    let mut env = guard.env();
    env.push((
        "PYTHONSTARTUP".to_owned(),
        startup.to_str().unwrap().to_owned(),
    ));
    let launch = || {
        let created = run_cli_with_env(
            &[
                "new-tab",
                "--starting-shell",
                "python",
                "--starting-directory",
                root.to_str().unwrap(),
            ],
            &env,
        );
        let id = crate::support::parse_tab_created(&created);
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while !started.try_exists().unwrap() {
            assert!(
                std::time::Instant::now() < deadline,
                "profile did not start"
            );
            thread::sleep(Duration::from_millis(20));
        }
        fs_err::remove_file(&started).unwrap();
        id
    };
    let pending = launch();
    let client = guard.env();
    let target = pending.clone();
    let viewing = thread::spawn(move || run_cli_with_env(&["view", &target], &client));
    parse_command_result(&run(&existing, "echo STILL_RESPONSIVE", 5.0))
        .assert_output(0, "STILL_RESPONSIVE");
    assert!(!viewing.is_finished());
    assert!(run_cli(&["close", "--tab-id", &pending]).status.success());
    let cancelled = viewing.join().unwrap();
    assert!(
        String::from_utf8_lossy(&cancelled.stderr).contains("closed before startup"),
        "{cancelled:?}"
    );
    let next = launch();
    assert_ne!(pending, next);
    let stopping = std::time::Instant::now();
    assert_lifecycle("stop", "stopped");
    assert!(stopping.elapsed() < Duration::from_secs(20));
}
