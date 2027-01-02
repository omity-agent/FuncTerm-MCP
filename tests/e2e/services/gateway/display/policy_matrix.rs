use super::wire::{McpSession, assert_field, assert_rejected, field, text};
use crate::support::locked_with_env;
use alloc::rc::Rc;
use rmcp::serde_json::{Value, json};
#[test]
fn schema_and_rejections_cover_every_privilege_and_output_policy_combination() {
    let daemon = Rc::new(locked_with_env(&[]));
    for privilege in [None, Some("normal"), Some("elevated")] {
        for output in [None, Some("separated"), Some("terminal")] {
            let mut arguments = vec!["--no-profile"];
            for (option, value) in [("--fix-privilege", privilege), ("--output-mode", output)] {
                if let Some(mode) = value {
                    arguments.extend([option, mode]);
                }
            }
            let mut session = McpSession::on(&daemon, &arguments);
            let response = session.request("tools/list", json!({}));
            let tools = field(&response, "/result/tools").as_array().unwrap();
            assert_eq!(tools.len(), 4, "{response}");
            for (name, parameter, policy) in [
                ("new_tab", "tabs", Some(("elevated", privilege.is_some()))),
                (
                    "run",
                    "commands",
                    Some(("separate_output", output.is_some())),
                ),
                ("manual_write", "inputs", None),
                ("view", "queries", None),
            ] {
                let tool = tools
                    .iter()
                    .find(|tool| text(tool, "/name") == name)
                    .unwrap();
                assert_references(tool);
                let batch = field(tool, &format!("/inputSchema/properties/{parameter}"));
                assert_field(batch, "/minItems", 1_u64);
                let items = field(batch, "/items");
                assert_field(items, "/type", "object");
                if name == "new_tab" {
                    let required = field(items, "/required").as_array().unwrap();
                    for key in ["target_device", "starting_shell"] {
                        let property = field(items, &format!("/properties/{key}"));
                        assert_field(property, "/type", json!(["string", "null"]));
                        assert!(!required.contains(&json!(key)));
                    }
                    let shells = field(items, "/properties/starting_shell/enum")
                        .as_array()
                        .unwrap();
                    for value in [json!(null), json!(""), json!("powershell")] {
                        assert!(shells.contains(&value));
                    }
                }
                if name == "view" {
                    let offset = field(items, "/properties/start_token");
                    assert_field(offset, "/minimum", 1_u64);
                    assert_field(offset, "/default", 1_u64);
                }
                let Some((property, fixed)) = policy else {
                    continue;
                };
                let choice = items.pointer(&format!("/properties/{property}"));
                assert_eq!(choice.is_none(), fixed, "{response}");
                if let Some(schema) = choice {
                    if name == "new_tab" {
                        assert_field(schema, "/type", "boolean");
                        assert_field(schema, "/default", false);
                        let required = field(items, "/required");
                        assert!(required.as_array().unwrap().contains(&json!(property)));
                    } else {
                        assert_field(schema, "/type", json!(["boolean", "null"]));
                    }
                } else {
                    for value in [false, true] {
                        let request = if name == "new_tab" {
                            json!({"tabs": [{"starting_shell": super::execution::SHELL, "elevated": value}]})
                        } else {
                            json!({"commands": [{"tab_id": "unused", "command": "echo UNUSED", "separate_output": value}], "wait_timeout": 0_u64})
                        };
                        assert_rejected(&session.call(name, request));
                    }
                }
            }
        }
    }
}
fn assert_references(value: &Value) {
    if let Some(object) = value.as_object() {
        assert!(!object.contains_key("$ref") || object.len() == 1, "{value}");
        for child in object.values() {
            assert_references(child);
        }
    } else if let Some(array) = value.as_array() {
        for child in array {
            assert_references(child);
        }
    }
}
#[test]
fn wait_timeout_limits_apply_to_schemas_and_calls_before_the_multiplier() {
    let daemon = Rc::new(locked_with_env(&[(
        "FUNCTERM_MCP_WAIT_TIMEOUT_DEFAULT",
        "0.4",
    )]));
    for version in ["2025-06-18", "2025-11-25"] {
        let mut session = McpSession::with_protocol_version(
            Rc::clone(&daemon),
            &[
                "--wait-timeout-min=0.25",
                "--wait-timeout-max=0.5",
                "--wait-timeout-multiplier=2",
                "--output-mode=terminal",
            ],
            version,
        );
        let response = session.request("tools/list", json!({}));
        for tool in field(&response, "/result/tools").as_array().unwrap() {
            if text(tool, "/name") != "new_tab" {
                let timeout = field(tool, "/inputSchema/properties/wait_timeout");
                assert_field(timeout, "/minimum", 0.25_f64);
                assert_field(timeout, "/maximum", 0.5_f64);
                assert_field(timeout, "/default", 0.4_f64);
                let required = field(tool, "/inputSchema/required").as_array().unwrap();
                assert!(!required.contains(&json!("wait_timeout")));
            }
        }
        for wait in [
            None,
            Some(0.24_f64),
            Some(0.25_f64),
            Some(0.5_f64),
            Some(0.51_f64),
        ] {
            for (name, mut arguments) in [
                (
                    "view",
                    json!({"queries": [{"id": "missing", "start_token": 1_u64}]}),
                ),
                (
                    "manual_write",
                    json!({"inputs": [{"tab_id": "missing", "text": "", "bytes": null}]}),
                ),
                (
                    "run",
                    json!({"commands": [{"tab_id": "missing", "command": "echo UNUSED"}]}),
                ),
            ] {
                if let Some(seconds) = wait {
                    arguments
                        .as_object_mut()
                        .unwrap()
                        .insert("wait_timeout".to_owned(), json!(seconds));
                }
                let called = session.call(name, arguments);
                assert_rejected(&called);
                assert_eq!(
                    called
                        .pointer("/result/structuredContent/results")
                        .is_some(),
                    wait.is_none_or(|seconds| (0.25_f64..=0.5_f64).contains(&seconds)),
                    "{called}"
                );
            }
        }
    }
}
