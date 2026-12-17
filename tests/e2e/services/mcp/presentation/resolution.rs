use super::{
    graphics_roundtrip::images,
    wire::{McpSession, command_result, result, text},
};
use base64_turbo::STANDARD;
use image::{
    ExtendedColorType, ImageEncoder as _,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use rmcp::serde_json::json;
fn blank_png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    let encoder =
        PngEncoder::new_with_quality(&mut bytes, CompressionType::Default, FilterType::NoFilter);
    encoder
        .write_image(
            &vec![0; usize::try_from(width * height).unwrap()],
            width,
            height,
            ExtendedColorType::L8,
        )
        .unwrap();
    bytes
}
#[test]
fn large_originals_survive_layout_and_archival() {
    let mut session = McpSession::new();
    let created = session.call("new_tab", json!({"tabs":[{"starting_shell":"python"}]}));
    let tab = text(result(&created), "/tab_id");
    let wide = blank_png(70_000, 1);
    let large = blank_png(7680, 4320);
    let source = format!(
        r"import sys
def emit(data):
    remaining = memoryview(data)
    while remaining:
        written = sys.stdout.buffer.write(remaining)
        if not written:
            raise OSError('incomplete output')
        remaining = remaining[written:]
png = b'{}'
emit(b'\x1b]1337;File=inline=1:{}\x07\r\n\x1b]1337;File=inline=1;width=10;height=3;preserveAspectRatio=0:' + png + b'\x07\r\nnext\r\n')
for i in range(0, len(png), 4096):
    header = b'a=t,i=78,f=100,' if i == 0 else b''
    more = b'1' if i + 4096 < len(png) else b'0'
    emit(b'\x1b_G' + header + b'q=2,m=' + more + b';' + png[i:i+4096] + b'\x1b\\')
emit(b'\x1b_Ga=p,i=78,c=3,r=2,q=2\x1b\\\r\nend\r\n\x1b]1337;File=inline=1:' + png + b'\x07\r\nlast')
sys.stdout.flush()",
        STANDARD.encode(&large),
        STANDARD.encode(&wide),
    );
    for separate in [false, true] {
        let reply = session.execute(tab, &source, separate, 15.0);
        let command = command_result(&reply);
        let id = text(command, "/command_id");
        let found = images(&reply);
        let lengths = found.iter().map(Vec::len).collect::<Vec<_>>();
        let output = text(command, if separate { "/stdout" } else { "/output" });
        assert_eq!(
            lengths,
            [wide.len(), large.len(), large.len(), large.len()],
            "separate={separate}, output={output:.180}"
        );
        assert!(found.iter().eq([&wide, &large, &large, &large]));
        assert_eq!(images(&session.view(&[(id, 1)], 1.0)), found);
        if !separate {
            assert!(
                output.contains("\u{fffc}\n\n\nnext\n\u{fffc}\n\nend"),
                "{output:?}"
            );
        }
        let cli = String::from_utf8(crate::support::run_cli(&["view", id]).stdout).unwrap();
        assert!(cli.contains(&STANDARD.encode(&large)));
        assert!(cli.contains(&STANDARD.encode(&wide)));
    }
}
