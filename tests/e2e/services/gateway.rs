mod display;
mod execution;
mod input_delivery;
mod inspection;
mod wire;
use itertools::Itertools as _;
use rmcp::serde_json::json;
use wire::{McpSession, assert_rejected, command_result, entries, text};
#[test]
fn mcp_rejects_invalid_batches_before_dispatch() {
    for (option, values) in [
        ("multiplier", ["0", "-0.5", "NaN", "inf", "-inf"]),
        ("min", ["-0.5", "NaN", "inf", "-inf", "1e99"]),
        ("max", ["-0.5", "NaN", "inf", "-inf", "1e99"]),
    ] {
        for value in values {
            let rejected =
                crate::support::run_cli(&["mcp", &format!("--wait-timeout-{option}={value}")]);
            assert!(!rejected.status.success(), "{rejected:?}");
        }
    }
    let mut session = McpSession::new();
    let directory = crate::support::temp_dir("rejected-dispatch");
    #[cfg(windows)]
    let temp = "%TMP%";
    #[cfg(unix)]
    let temp = "${TMPDIR}";
    let start = std::path::Path::new(temp)
        .join(directory.strip_prefix(crate::support::temp_root()).unwrap());
    let tabs: Vec<_> = [crate::support::exe(), start]
        .iter()
        .map(|cwd| json!({"starting_shell": execution::SHELL, "starting_directory": cwd}))
        .collect();
    let creation = session.call("new_tab", json!({"tabs": tabs}));
    let (invalid, valid) = wire::tabs(&creation)
        .iter()
        .collect_tuple()
        .unwrap_or_else(|| panic!("unexpected batch: {creation}"));
    let failed_tab = text(invalid, "/id");
    for response in [
        session.view(&[(failed_tab, 1)], 0.0),
        session.execute(failed_tab, "echo NEVER", true, 0.0),
        session.call(
            "manual_write",
            json!({"inputs":[{"tab_id": failed_tab, "text":"x"}], "wait_timeout":0_u64}),
        ),
    ] {
        assert!(
            text(entries(&response).first().unwrap(), "/error").contains("starting_directory"),
            "{response}"
        );
    }
    let tab = text(valid, "/id");
    let duplicate = json!({"tab_id": tab, "command": "echo UNEXPECTED > rejected.txt"});
    let batches = [
        ("new_tab", json!({"tabs": []})),
        ("run", json!({"commands": [], "wait_timeout": 0_u64})),
        ("manual_write", json!({"inputs": [], "wait_timeout": 0_u64})),
        ("view", json!({"queries": [], "wait_timeout": 0_u64})),
        (
            "run",
            json!({"commands": [duplicate, duplicate], "wait_timeout": 0_u64}),
        ),
        (
            "view",
            json!({"queries": [{"id": tab}], "wait_timeout": -1_i64}),
        ),
    ];
    let offsets = [json!(-1_i64), json!(0_u64), json!(1.5_f64), json!(null)].map(|offset| {
        (
            "view",
            json!({"queries": [{"id": tab, "start_token": offset}], "wait_timeout": 0_u64}),
        )
    });
    for (name, arguments) in batches.into_iter().chain(offsets) {
        let response = session.call(name, arguments);
        assert_rejected(&response);
        assert!(
            response
                .pointer("/result/structuredContent/results")
                .is_none(),
            "{response}"
        );
    }
    let mixed = session.call(
        "new_tab",
        json!({"tabs": [
            {"starting_shell": "unknown"}, {"starting_shell": "python"}
        ]}),
    );
    assert_rejected(&mixed);
    wire::assert_field(&mixed, "/result/structuredContent/errors/0/index", 0_u64);
    let created = wire::tabs(&mixed).iter().exactly_one().unwrap();
    wire::assert_field(created, "/type", "Python");
    assert_ne!(text(created, "/id"), tab);
    let recovered = session.execute(tab, "echo DISPATCH_RECOVERED", true, 5.0);
    assert!(text(command_result(&recovered), "/stdout").contains("DISPATCH_RECOVERED"));
    assert!(!directory.join("rejected.txt").exists());
}
#[cfg(windows)]
#[test]
fn empty_shell_uses_comspec_unless_a_shell_is_selected() {
    let cmd = crate::support::required_executable(&["cmd.exe"]);
    let daemon = alloc::rc::Rc::new(crate::support::locked_with_env(&[(
        "ComSpec",
        cmd.to_str().unwrap(),
    )]));
    let mut session = McpSession::on(&daemon, &["--no-profile", "--fix-privilege=normal"]);
    let created = session.call(
        "new_tab",
        json!({"tabs": [
            {}, {"starting_shell": null}, {"starting_shell": ""}, {"starting_shell": "python"}
        ]}),
    );
    let reported = wire::tabs(&created)
        .iter()
        .map(|entry| text(entry, "/type"))
        .collect::<Vec<_>>();
    assert_eq!(
        reported,
        ["Windows CMD", "Windows CMD", "Windows CMD", "Python"]
    );
    let queries = wire::tabs(&created)
        .iter()
        .map(|entry| (text(entry, "/id"), 1))
        .collect::<Vec<_>>();
    let viewed = session.view(&queries, 0.0);
    let types = entries(&viewed)
        .iter()
        .map(|entry| text(entry, "/result/shell/type"))
        .collect::<Vec<_>>();
    assert_eq!(types, reported);
}

#[test]
fn hosted_daemon_control_returns_the_command_result_before_shutdown() {
    use crate::support::{create_tab, locked_with_env, run_cli, temp_root};
    use alloc::rc::Rc;
    #[cfg(windows)]
    let helper = "& $env:FUNCTERM_HELPER_EXECUTABLE";
    #[cfg(unix)]
    let helper = "\"$FUNCTERM_HELPER_EXECUTABLE\"";
    for action in ["stop", "restart"] {
        let daemon = Rc::new(locked_with_env(&[]));
        let mut stdio = McpSession::on(&daemon, &["--no-profile"]);
        let tab = create_tab(&temp_root(), execution::SHELL);
        let command = format!("{helper} daemon {action}");
        let forced = format!("{command} --force");
        #[cfg(windows)]
        let stale = format!("$env:FUNCTERM_COMMAND_ID = 'expired'; {forced}");
        #[cfg(unix)]
        let stale = format!("FUNCTERM_COMMAND_ID=expired {forced}");
        for (source, message) in [(command, "--force"), (stale, "active command")] {
            let rejected = stdio.execute(&tab, &source, true, 10.0);
            let result = command_result(&rejected);
            wire::assert_field(result, "/exit_code", 1_i32);
            assert!(text(result, "/stderr").contains(message), "{rejected}");
        }
        let response = if action == "stop" {
            stdio.execute(&tab, &forced, true, 10.0)
        } else {
            let mut http = wire::HttpSession::new(&daemon, "2025-11-25");
            http.call(
                "run",
                json!({
                    "commands": [{"tab_id": tab, "command": forced, "separate_output": false}],
                    "wait_timeout": 10_u64
                }),
            )
        };
        wire::assert_finished_output(
            command_result(&response),
            if action == "stop" {
                "/stdout"
            } else {
                "/output"
            },
            &format!("daemon {action} requested"),
        );
        let status = run_cli(&["daemon", "stop"]);
        assert!(status.status.success(), "{status:?}");
        let expected = if action == "stop" {
            "daemon is not running"
        } else {
            "daemon stopped"
        };
        assert_eq!(String::from_utf8(status.stdout).unwrap().trim(), expected);
    }
}
