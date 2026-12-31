use super::wire::{McpSession, command_result, field, text};
use base64_turbo::STANDARD;
use rmcp::serde_json::Value;
pub(super) fn encode(image: impl Into<image::DynamicImage>, format: image::ImageFormat) -> Vec<u8> {
    let mut data = std::io::Cursor::new(Vec::new());
    image.into().write_to(&mut data, format).unwrap();
    data.into_inner()
}
fn rgba(encoded: &[u8]) -> Vec<u8> {
    image::load_from_memory(encoded)
        .unwrap()
        .into_rgba8()
        .into_raw()
}
pub(super) fn images(response: &Value) -> Vec<Vec<u8>> {
    field(response, "/result/content")
        .as_array()
        .unwrap()
        .iter()
        .filter(|block| text(block, "/type") == "image")
        .map(|block| {
            assert_eq!(text(block, "/mimeType"), "image/png");
            let bytes = STANDARD.decode(text(block, "/data")).unwrap();
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            bytes
        })
        .collect()
}
#[test]
fn terminal_graphics_survive_command_archival_and_cli_replay() {
    let mut session = McpSession::new();
    let png = encode(
        image::RgbaImage::from_pixel(2, 1, image::Rgba([8, 9, 10, 11])),
        image::ImageFormat::Png,
    );
    let source = format!(
        r"import sys
_ = sys.stdout.buffer.write(b'left\x1b]1337;File=inline=1:{}\x07middle\x1b_Ga=T,q=2,f=24,s=2,v=1,m=1;/wAA\x1b\\\x1b_Gm=0;AP8A\x1b\\right\r\n\x1bPq#1;2;0;0;100#1~\x1b\\\r\nend')
sys.stdout.flush()",
        STANDARD.encode(&png)
    );
    for separate in [true, false] {
        let tab = session.python_tab();
        let response = session.execute(&tab, &source, separate, 10.0);
        let found = images(&response);
        assert_eq!(found.len(), 3, "{response}");
        assert!(text(&response, "/result/content/0/text").ends_with("left"));
        assert_eq!(text(&response, "/result/content/2/text"), "middle");
        assert_eq!(text(&response, "/result/content/4/text"), "right");
        assert!(text(&response, "/result/content/6/text").starts_with("end"));
        let [first, second, third] = found.first_chunk::<3>().unwrap().each_ref();
        assert_eq!(first, &png);
        assert_eq!(
            image::load_from_memory(second)
                .unwrap()
                .into_rgb8()
                .into_raw(),
            [255, 0, 0, 0, 255, 0]
        );
        assert_eq!(
            image::load_from_memory(third)
                .unwrap()
                .into_rgba8()
                .get_pixel(0, 0)
                .0,
            [0, 0, 255, 255]
        );
        let command = command_result(&response);
        let id = text(command, "/command_id");
        let output = text(command, if separate { "/stdout" } else { "/output" });
        assert!(
            output.contains("left\u{fffc}middle\u{fffc}right"),
            "{output:?}"
        );
        assert_eq!(images(&session.view(&[(id, 1)], 1.0)), found);
        let replay = String::from_utf8(crate::support::run_cli(&["view", id]).stdout).unwrap();
        for signature in ["\x1b]1337;File=", "\x1b_Ga=T", "\x1bP"] {
            assert!(replay.contains(signature), "{replay:?}");
        }
        if !separate {
            assert_eq!(images(&session.view(&[(id, 1000)], 1.0)).len(), 0);
            assert_eq!(images(&session.view(&[(&tab, 1)], 1.0)), found);
            let closed = crate::support::run_cli(&["close", "--tab-id", &tab]);
            assert!(closed.status.success(), "{closed:?}");
            let history = session.view(&[(id, 1), (&tab, 1)], 0.0);
            for entry in super::wire::entries(&history) {
                super::wire::assert_field(entry, "/result/shell/alive", false);
            }
            assert_eq!(
                images(&history),
                [found.as_slice(), found.as_slice()].concat()
            );
        }
    }
}
#[test]
fn inline_transfer_and_stored_kitty_placement_emit_only_displayed_images() {
    let mut session = McpSession::new();
    let tab = session.python_tab();
    let bmp = encode(
        image::RgbImage::from_pixel(20, 10, image::Rgb([30, 40, 50])),
        image::ImageFormat::Bmp,
    );
    let encoded = STANDARD.encode(bmp);
    let original = encode(
        image::GrayImage::from_pixel(1, 1, image::Luma([116])),
        image::ImageFormat::Png,
    );
    let grayscale = STANDARD.encode(&original);
    let (first, last) = encoded.split_at(24);
    let zlib = STANDARD.encode(miniz_oxide::deflate::compress_to_vec_zlib(
        &[11, 12, 13, 14],
        6,
    ));
    let command = format!(
        r"import sys
_ = sys.stdout.buffer.write(b'\x1b]1337;File=inline=0:{encoded}\x07\x1b]1337;MultipartFile=inline=1\x07\x1b]1337;FilePart={first}\x07\x1b]1337;FilePart={last}\x07\x1b]1337;FileEnd\x07')
_ = sys.stdout.buffer.write(b'\x1b_Ga=t,i=8,q=2,f=32,s=1,v=1,o=z;{zlib}\x1b\\\x1b_Ga=p,i=8,q=2\x1b\\\x1b_Ga=t,i=9,f=100,q=2;{grayscale}\x1b\\\x1b_Ga=p,i=9,q=2\x1b\\')
sys.stdout.flush()"
    );
    let reply = session.execute(&tab, &command, false, 10.0);
    let found = images(&reply);
    assert_eq!(found.len(), 3, "{reply}");
    let [file, raw, placed] = found.first_chunk::<3>().unwrap().each_ref();
    assert_eq!(placed, &original);
    let decoded = image::load_from_memory(file).unwrap().into_rgb8();
    assert_eq!(decoded.dimensions(), (20, 10));
    assert_eq!(decoded.get_pixel(0, 0).0, [30, 40, 50]);
    assert_eq!(rgba(raw), [11, 12, 13, 14]);
}
#[test]
fn kitty_local_media_are_materialized_before_replay() {
    let mut session = McpSession::new();
    for separate in [false, true] {
        let tab = session.python_tab();
        let root = crate::support::temp_dir("tty-graphics-protocol");
        let file = root.join("input.rgb");
        let temporary = root.join("transfer.rgb");
        std::fs::write(&file, [0, 1, 2, 3, 4]).unwrap();
        std::fs::write(&temporary, [5, 6, 7]).unwrap();
        let ordinary = STANDARD.encode(file.to_str().unwrap());
        let once = STANDARD.encode(temporary.to_str().unwrap());
        let name = format!("ft-{}", nanoid::nanoid!());
        #[cfg(windows)]
        let setup = format!(
            "import mmap\nmapping=mmap.mmap(-1,4,tagname='{name}')\nmapping[:]=bytes([8,9,10,11])"
        );
        #[cfg(unix)]
        let setup = format!(
            "from multiprocessing import shared_memory\nmapping=shared_memory.SharedMemory(name='{name}',create=True,size=4)\nmapping.buf[:4]=bytes([8,9,10,11])"
        );
        let memory = STANDARD.encode(if cfg!(windows) {
            name
        } else {
            format!("/{name}")
        });
        let command = format!(
            r"import sys
{setup}
_ = sys.stdout.buffer.write(b'\x1b_Ga=T,t=f,f=24,s=1,v=1,q=2,O=1,S=3;{ordinary}\x1b\\\x1b_Ga=T,t=t,f=24,s=1,v=1,q=2;{once}\x1b\\\x1b_Ga=T,t=s,f=32,s=1,v=1,q=2;{memory}\x1b\\')
sys.stdout.flush()"
        );
        let response = session.execute(&tab, &command, separate, 15.0);
        let found = images(&response);
        assert_eq!(found.len(), 3, "{response}");
        let expected = [[1, 2, 3, 255], [5, 6, 7, 255], [8, 9, 10, 11]];
        for (encoded, pixel) in found.iter().zip(expected) {
            assert_eq!(rgba(encoded), pixel);
        }
        assert!(file.exists());
        assert!(!temporary.exists());
        std::fs::remove_file(&file).unwrap();
        let id = text(command_result(&response), "/command_id");
        assert_eq!(images(&session.view(&[(id, 1)], 1.0)), found);
        let cli = String::from_utf8(crate::support::run_cli(&["view", id]).stdout).unwrap();
        assert_eq!(cli.matches("\x1b_Ga=T").count(), 3);
        assert!(!cli.contains(&ordinary));
    }
}
