use super::wire::{McpSession, command_result, result, text};
use base64_turbo::STANDARD;
use rmcp::serde_json::json;
fn capture(headers: [&str; 2], separator: &str, tail: &str) -> (String, String) {
    let mut session = McpSession::new();
    let created = session.call("new_tab", json!({"tabs":[{"starting_shell":"python"}]}));
    let tab = text(result(&created), "/tab_id");
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(5, 3, image::Rgb([11, 22, 33]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let data = STANDARD.encode(png.get_ref());
    let [first, second] =
        headers.map(|header| format!("\x1b]1337;File={header};inline=1:{data}\x07"));
    let payload = format!("start\r\n{first}{separator}{second}\r\nend{tail}");
    let source = format!(
        "import sys, base64\n_ = sys.stdout.buffer.write(base64.b64decode('{}'))\nsys.stdout.flush()",
        STANDARD.encode(payload.as_bytes())
    );
    let reply = session.execute(tab, &source, false, 10.0);
    let images = super::wire::field(&reply, "/result/content")
        .as_array()
        .unwrap()
        .iter()
        .filter(|block| text(block, "/type") == "image")
        .map(|block| text(block, "/data"))
        .collect::<Vec<_>>();
    assert_eq!(images, [data.as_str(); 2]);
    let command = command_result(&reply);
    let id = text(command, "/command_id");
    let check_blocks = |response: &rmcp::serde_json::Value| {
        let blocks = super::wire::field(response, "/result/content")
            .as_array()
            .unwrap();
        let between = blocks
            .iter()
            .skip_while(|block| text(block, "/type") != "image")
            .skip(1)
            .take_while(|block| text(block, "/type") != "image")
            .map(|block| text(block, "/text"))
            .collect::<String>();
        assert_eq!(between, separator.replace("\r\n", "\n"));
        assert!(text(blocks.last().unwrap(), "/text").starts_with("\nend"));
    };
    check_blocks(&reply);
    if tail.is_empty() {
        check_blocks(&session.view(&[(tab, 1)], 1.0));
    }
    let replay = |key| {
        let cli = String::from_utf8(crate::support::run_cli(&["view", key]).stdout).unwrap();
        let (_, body) = cli.split_once("start\n").unwrap();
        body.split_once("\nend").unwrap().0.replace(&data, "PNG")
    };
    let screen = tail.is_empty().then(|| replay(tab));
    assert!(
        crate::support::run_cli(&["close", "--tab-id", tab])
            .status
            .success()
    );
    let archived = replay(id);
    check_blocks(&session.view(&[(id, 1)], 1.0));
    if let Some(live) = screen {
        assert_eq!(live, archived);
    }
    (archived, text(command, "/output").to_owned())
}
#[test]
fn repeated_png_keeps_each_display_header() {
    let (replay, _) = capture(
        ["width=4;height=2", "width=8;height=2;preserveAspectRatio=0"],
        "\r\n",
        "",
    );
    let headers = replay
        .split('\x07')
        .filter_map(|part| part.split_once("File=").map(|(_, header)| header))
        .collect::<Vec<_>>();
    assert_eq!(
        headers,
        [
            "width=4;height=2;inline=1:PNG",
            "width=8;height=2;preserveAspectRatio=0;inline=1:PNG"
        ]
    );
}
#[test]
fn multiline_images_do_not_replay_their_own_cursor_motion() {
    let header = "width=6;height=3;preserveAspectRatio=0";
    let (replay, output) = capture([header; 2], "\r\n\r\nmiddle\r\n", "");
    let sequence = format!("\x1b]1337;File={header};inline=1:PNG\x07");
    assert_eq!(replay, format!("{sequence}\n\nmiddle\n{sequence}"));
    assert_eq!(output, "start\n\u{fffc}\n\n\n\nmiddle\n\u{fffc}\n\n\nend");
}
#[test]
fn adjacent_single_cell_images_survive_scrollback() {
    let header = "width=1;height=1;preserveAspectRatio=0";
    let (replay, _) = capture([header; 2], "", &"\r\nscroll".repeat(100));
    let sequence = format!("\x1b]1337;File={header};inline=1:PNG\x07");
    assert_eq!(replay, sequence.repeat(2));
}
#[test]
fn stationary_images_preserve_explicit_line_breaks() {
    let header = "width=4;height=2;preserveAspectRatio=0;doNotMoveCursor=1";
    let (replay, _) = capture([header; 2], "\r\n\r\n\r\n", "");
    let sequence =
        "\x1b]1337;File=width=4;height=2;preserveAspectRatio=0;inline=1;doNotMoveCursor=1:PNG\x07";
    assert_eq!(replay, format!("{sequence}\n\n\n{sequence}"));
}
