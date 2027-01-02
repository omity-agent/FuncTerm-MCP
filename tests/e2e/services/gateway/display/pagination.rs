use super::{
    execution::create_tabs,
    wire::{
        McpSession, assert_field, command_result, entries, field, result, text, text_documents,
    },
};
use crate::support::tagged_content;
#[cfg(windows)]
const OUTPUT_COMMAND: &str = "[Console]::Write(\"hello world 你好 🧠🚀 <|endoftext|>`nTAIL\")";
#[cfg(not(windows))]
const OUTPUT_COMMAND: &str = "printf '%s\\n%s' 'hello world 你好 🧠🚀 <|endoftext|>' 'TAIL'";
#[test]
fn token_offsets_preserve_unicode_totals_and_saved_command_and_screen_output() {
    let mut session = McpSession::new();
    let [tab] = create_tabs(&mut session);
    let accepted = session.execute(&tab, OUTPUT_COMMAND, false, 5.0);
    let command = command_result(&accepted);
    let output = text(command, "/output");
    let id = text(command, "/command_id");
    let tokenizer = toktok::Tokenizer::builtin("o200k_base").unwrap();
    let total = tokenizer.count(output.as_bytes());
    assert!(output.contains("你好 🧠🚀"), "{accepted}");
    assert_field(command, "/total_output_tokens", total);
    assert_eq!(
        tagged_content(&text_documents(&accepted).concat(), "TOTAL_OUTPUT_TOKENS"),
        Some(format!("\n{total}\n").as_str())
    );
    let queries = (1..=total + 2)
        .chain(core::iter::once(usize::MAX))
        .map(|start| (id, start))
        .collect::<Vec<_>>();
    let batched = session.view(&queries, 0.0);
    assert_eq!(entries(&batched).len(), queries.len());
    for (entry, &(_, start)) in entries(&batched).iter().zip(&queries) {
        let saved = field(entry, "/result/command");
        assert_eq!(
            text(saved, "/output"),
            expected_suffix(&tokenizer, output, start),
            "{batched}"
        );
        assert_field(saved, "/total_output_tokens", total);
        assert_field(saved, "/finished", true);
        assert_field(saved, "/exit_code", 0_i32);
    }
    let mut expected = command.clone();
    expected
        .as_object_mut()
        .unwrap()
        .remove("command_id")
        .unwrap();
    assert_field(
        &batched,
        "/result/structuredContent/results/0/result/command",
        expected,
    );
    let full = session.view(&[(&tab, 1)], 0.1);
    let screen = text(result(&full), "/screen");
    assert!(screen.contains("TAIL"), "{full}");
    let screen_tokens = tokenizer.count(screen.as_bytes());
    for start in [1, 2, 3, screen_tokens + 1, screen_tokens + 2, usize::MAX] {
        let viewed = session.view(&[(&tab, start)], 0.0);
        assert_eq!(
            text(result(&viewed), "/screen"),
            expected_suffix(&tokenizer, screen, start),
            "{viewed}"
        );
    }
    #[cfg(windows)]
    let noop = "$null = 1";
    #[cfg(not(windows))]
    let noop = ":";
    let empty = session.execute(&tab, noop, false, 5.0);
    let empty_command = command_result(&empty);
    assert_field(empty_command, "/total_output_tokens", 0_u64);
    assert_field(empty_command, "/output", "");
    let empty_id = text(empty_command, "/command_id");
    for start in [1, 2, usize::MAX] {
        let viewed = session.view(&[(empty_id, start)], 0.0);
        assert_field(command_result(&viewed), "/total_output_tokens", 0_u64);
        assert_field(command_result(&viewed), "/output", "");
    }
}
pub(super) fn expected_suffix<'text>(
    tokenizer: &toktok::Tokenizer,
    text: &'text str,
    start_token: usize,
) -> &'text str {
    let ids = tokenizer.encode(text.as_bytes());
    let prefix = ids
        .get(..(start_token - 1).min(ids.len()))
        .unwrap_or_else(|| panic!("token prefix is outside its encoding"));
    let skipped = tokenizer.decode(prefix);
    text.get(text.floor_char_boundary(skipped.len())..).unwrap()
}
#[test]
fn scrollback_pages_match_whole_text_before_and_after_completion() {
    let mut session = McpSession::new();
    let tab = session.python_tab();
    let started = session.execute(
        &tab,
        r"for i in range(13):
    print(('abc123 ' * 24 + '你好\n\n') * 50, end='')
print('READY', flush=True)
_ = input()
print('DONE')",
        false,
        0.1,
    );
    let id = text(command_result(&started), "/command_id");
    let tokenizer = toktok::Tokenizer::builtin("o200k_base").unwrap();
    let deadline = std::time::Instant::now() + core::time::Duration::from_secs(30);
    for marker in ["READY", "DONE"] {
        let response = loop {
            let current = session.view(&[(id, 1)], 0.3);
            let result = command_result(&current);
            if text(result, "/output").ends_with(marker) {
                assert_field(result, "/finished", marker == "DONE");
                break current;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "missing marker {marker}"
            );
        };
        let result = command_result(&response);
        let output = text(result, "/output");
        let line = format!("{}你好\n\n", "abc123 ".repeat(24));
        assert!(output.starts_with(&line.repeat(650)));
        let total = tokenizer.count(output.as_bytes());
        assert_field(result, "/total_output_tokens", total);
        for start in [16 * 1024, 16 * 1024 + 1, total - 7, total + 1, usize::MAX] {
            let page = session.view(&[(id, start)], 0.0);
            let command = command_result(&page);
            assert_field(command, "/total_output_tokens", total);
            assert_eq!(
                text(command, "/output"),
                expected_suffix(&tokenizer, output, start)
            );
        }
        if marker == "READY" {
            session.call("manual_write", rmcp::serde_json::json!({"inputs":[{"tab_id":tab,"text":"\r"}],"wait_timeout":0_u64}));
        }
    }
}
