use crate::support::{
    SHELL, locked, locked_with_env, parse_tab_created, run_cli, run_cli_with_env, tab_view,
};
use core::net::SocketAddr;
use reqwest::blocking::Client;
use rmcp::serde_json::{Value, json};

fn local_tab(address: &str) {
    let result = run_cli(&[
        "new-tab",
        "--target-device",
        address,
        "--starting-shell",
        SHELL,
        "--no-profile",
    ]);
    let tab = parse_tab_created(&result);
    assert!(!tab.contains('@'));
    assert!(tab_view(&tab).alive);
    assert!(run_cli(&["close", "--tab-id", &tab]).status.success());
}

#[test]
fn offline_daemon_keeps_local_tabs_without_binding_http() {
    let daemon = locked();
    let online = run_cli(&["daemon", "start", "--offline"]);
    assert!(!online.status.success());
    assert!(String::from_utf8_lossy(&online.stderr).contains("restart --offline"));
    let settings = daemon.env();
    for operation in ["restart", "start"] {
        let offline = run_cli_with_env(&["daemon", operation, "--offline"], &settings);
        assert!(offline.status.success(), "{offline:?}");
        let query = run_cli(&["daemon", "address"]);
        assert!(!query.status.success());
        assert!(String::from_utf8_lossy(&query.stderr).contains("offline"));
        for address in ["", "::1", "127.0.0.1", "::ffff:127.0.0.1"] {
            local_tab(address);
        }
        if let Some(adapter) = if_addrs::get_if_addrs()
            .unwrap()
            .iter()
            .find(|item| !item.is_loopback() && item.is_oper_up())
        {
            local_tab(&adapter.ip().to_string());
        }
        for request in [
            &["new-tab", "--target-device", "192.0.2.1"][..],
            &["view", "command-example@2001:db8::1"],
        ] {
            let response = run_cli(request);
            assert!(!response.status.success(), "{response:?}");
            assert!(
                String::from_utf8_lossy(&response.stderr).contains("offline mode"),
                "{response:?}"
            );
        }
        assert!(run_cli(&["daemon", "stop"]).status.success());
    }
}

#[test]
fn simultaneous_daemons_report_their_own_assigned_addresses() {
    let mut first = locked();
    let mut second = locked();
    let addresses = [&mut first, &mut second].map(|daemon| {
        let ready = daemon.http_address().parse::<SocketAddr>().unwrap();
        assert!(ready.ip().is_loopback());
        assert_ne!(ready.port(), 0);
        daemon.refresh_address();
        assert_eq!(daemon.http_address(), ready.to_string());
        ready
    });
    assert_ne!(addresses[0], addresses[1]);
}

#[test]
fn invalid_and_non_unicast_targets_are_not_local_tabs() {
    let _daemon = locked();
    for address in [
        "localhost",
        "127.0.0.1:3000",
        "224.0.0.1",
        "ff02::1",
        "::ffff:224.0.0.1",
    ] {
        let result = run_cli(&["new-tab", "--target-device", address]);
        assert!(!result.status.success(), "{result:?}");
    }
}

#[test]
fn peer_endpoint_runs_tabs_but_does_not_accept_browser_or_lifecycle_requests() {
    let daemon = locked_with_env(&[("FUNCTERM_MCP_HTTP_BIND", "::1")]);
    let endpoint = format!("http://{}/functerm/tabs", daemon.http_address());
    let client = Client::builder().no_proxy().build().unwrap();
    let identity = client
        .head(&endpoint)
        .send()
        .unwrap()
        .error_for_status()
        .unwrap();
    assert!(!identity.headers()["x-functerm-instance"].is_empty());
    let post = |action: &Value| {
        client
            .post(&endpoint)
            .header("Content-Type", "application/msgpack")
            .body(rmp_serde::to_vec(action).unwrap())
    };
    let open = json!({"NewTab":[null,["",SHELL,false,false]]});
    assert_eq!(
        post(&open)
            .header("Origin", "https://example.org")
            .send()
            .unwrap()
            .status(),
        reqwest::StatusCode::FORBIDDEN
    );
    assert_eq!(
        post(&json!("Shutdown")).send().unwrap().status(),
        reqwest::StatusCode::BAD_REQUEST
    );
    let call = |action: &Value| {
        let data = post(action)
            .send()
            .unwrap()
            .error_for_status()
            .unwrap()
            .bytes()
            .unwrap();
        rmp_serde::from_slice::<Result<Value, String>>(&data)
            .unwrap()
            .unwrap()
    };
    let created = call(&open);
    let tab = created.pointer("/TabCreated/0").unwrap().as_str().unwrap();
    let output = call(&json!({"Run":[tab, "echo PEER_EXECUTION",true,[10_u64,0_u32]]}));
    let id = output
        .pointer("/CommandAccepted/0")
        .unwrap()
        .as_str()
        .unwrap();
    let observed = call(&json!({"View":[id,[10_u64,0_u32],1_usize]}));
    assert!(
        observed.to_string().contains("PEER_EXECUTION"),
        "{observed}"
    );
    assert_eq!(call(&json!({"Close":[tab]})), json!({"TabClosed":[tab]}));
}
