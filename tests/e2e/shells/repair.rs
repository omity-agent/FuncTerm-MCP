use crate::support::{
    complete_command, create_tab, manual_write, parse_command_id, parse_command_result,
    parse_tab_view, run, run_cli, tagged_content, temp_dir, wait_for_completion, wait_for_stdout,
};
#[test]
fn python_captures_native_standard_streams() {
    let (_guard, tab) = crate::support::session("python");
    let result = complete_command(
        &tab,
        "import os, subprocess, sys\nos.write(1, b'NATIVE_OUT\\n')\nos.write(2, b'NATIVE_ERR\\n')\nsubprocess.run([sys.executable, '-c', \"print('CHILD_OUT')\"])",
    );
    assert_eq!(result.exit_code, Some(0_i32), "{result:?}");
    for expected in ["NATIVE_OUT", "CHILD_OUT"] {
        assert!(result.stdout.contains(expected), "{result:?}");
    }
    assert!(result.stderr.contains("NATIVE_ERR"), "{result:?}");
}
#[test]
fn bun_capture_reaches_console_and_native_writes() {
    let (_guard, tab) = crate::support::session("bun");
    let source = "console.log(typeof console.log('HOST_OUT')); await Bun.write(Bun.stdout, 'NATIVE_OUT\\n'); await Bun.write(Bun.stderr, 'NATIVE_ERR\\n'); (await import('node:child_process')).spawnSync(process.execPath, ['-e', \"console.log('CHILD_OUT'); console.error('CHILD_ERR')\"], {stdio:'inherit'});";
    let result = complete_command(&tab, source);
    assert_eq!(result.exit_code, Some(0_i32), "{result:?}");
    for expected in ["HOST_OUT", "NATIVE_OUT", "undefined", "CHILD_OUT"] {
        assert!(result.stdout.contains(expected), "{result:?}");
    }
    for expected in ["NATIVE_ERR", "CHILD_ERR"] {
        assert!(result.stderr.contains(expected), "{result:?}");
        assert!(!result.stdout.contains(expected), "{result:?}");
    }
}
#[test]
fn nushell_retains_lexical_variables_and_waits_for_input() {
    let (_guard, tab) = crate::support::session("nu");
    let defined = complete_command(&tab, "let x = 1; mut y = 2; let callback = { $x }");
    assert_eq!(defined.exit_code, Some(0_i32), "{defined:?}");
    let query = complete_command(&tab, "$y = $y + (do $callback); print $y");
    query.assert_output(0, "3");
    let started = run(&tab, "let answer = input '提示> '; print $answer", 0.5);
    assert!(!parse_command_result(&started).finished, "{started:?}");
    assert!(manual_write(&tab, b"USER_ANSWER\r\n", 0.5).status.success());
    let result = wait_for_completion(&started);
    result.assert_output(0, "USER_ANSWER");
}
#[cfg(windows)]
#[test]
fn cmd_lf_unicode_and_interactive_for_preserve_percent_cwd() {
    let _guard = crate::support::locked();
    let cwd = temp_dir("percent % cwd");
    fs_err::create_dir(cwd.join("search")).unwrap();
    fs_err::write(cwd.join("search/lookup.cmd"), "@echo SEARCH_PATH_READY").unwrap();
    let tab = create_tab(&cwd, "cmd");
    for (source, expected) in [
        (
            "set \"PATH=;%CD%\\search;%PATH%;;\"\necho SEARCH_PATH_READY",
            "SEARCH_PATH_READY",
        ),
        ("lookup", "SEARCH_PATH_READY"),
        (
            "python -c \"print('SEARCH_PATH_READY')\"",
            "SEARCH_PATH_READY",
        ),
        ("echo A\necho 中文", "中文"),
        ("echo A\necho é", "é"),
        ("for %i in (A B) do @echo %i", "B"),
    ] {
        let result = complete_command(&tab, source);
        result.assert_output(0, expected);
        assert!(result.cwd.contains("percent % cwd"), "{result:?}");
    }
}
#[test]
fn interrupted_shells_return_to_a_usable_prompt() {
    let _guard = crate::support::locked();
    for (shell, source, ready, after) in [
        (
            "bash",
            "echo INTERRUPT_READY\nsleep 30",
            "INTERRUPT_READY",
            "printf 'AFTER_INTERRUPT\\n'",
        ),
        (
            "nu",
            "print INTERRUPT_READY\nsleep 30sec",
            "INTERRUPT_READY",
            "print AFTER_INTERRUPT",
        ),
        #[cfg(windows)]
        (
            "cmd",
            "ping -n 30 127.0.0.1",
            "127.0.0.1",
            "echo AFTER_INTERRUPT",
        ),
    ] {
        let tab = create_tab(&temp_dir(shell), shell);
        let setup = if shell == "bash" {
            r#"PROMPT_COMMAND='printf "\033]2;PROMPT_WINDOW\007"'; printf '\033]2;COMMAND_WINDOW\007'"#
        } else {
            "echo CWD_READY"
        };
        let cwd = complete_command(&tab, setup).cwd;
        let accepted = run(&tab, source, 0.0);
        let id = parse_command_id(&accepted);
        wait_for_stdout(&id, ready, core::time::Duration::from_secs(15));
        let interrupted = manual_write(&tab, &[3], 0.5);
        assert!(interrupted.status.success(), "{shell}: {interrupted:?}");
        if shell == "cmd" {
            let deadline = std::time::Instant::now() + core::time::Duration::from_secs(3);
            loop {
                let active = crate::support::command_view(&id);
                if active.finished {
                    break;
                }
                let current = parse_tab_view(&run_cli(&["view", &tab, "--wait-timeout", "0.1"]));
                if current.screen.contains("Terminate batch job")
                    || active.stdout.contains("Terminate batch job")
                {
                    let _confirmed = manual_write(&tab, b"Y\r", 0.2);
                }
                if std::time::Instant::now() >= deadline {
                    break;
                }
            }
        }
        let result = wait_for_completion(&accepted);
        let expected_code = if shell == "nu" { 1_i32 } else { 130_i32 };
        assert_eq!(result.exit_code, Some(expected_code), "{shell}: {result:?}");
        assert_eq!(result.cwd, cwd, "{shell}: {result:?}");
        if shell == "bash" {
            for target in [&id, &tab] {
                let document = String::from_utf8(run_cli(&["view", target]).stdout).unwrap();
                assert_eq!(
                    tagged_content(&document, "TITLE"),
                    Some("\nCOMMAND_WINDOW\n"),
                    "{document}"
                );
            }
        }
        assert!(
            !matches!(result.time_consumption.as_str(), "0ns" | "0.00ms"),
            "{shell}: {result:?}"
        );
        assert!(
            complete_command(&tab, after)
                .stdout
                .contains("AFTER_INTERRUPT"),
            "{shell}"
        );
    }
}
