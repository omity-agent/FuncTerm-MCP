use super::{emulation, graphics::Graphics};
use crate::runtime::protocol::{Attachment, RichText};
use encoding_rs::{Decoder, DecoderResult};
use portable_pty::PtySize;
use wezterm_escape_parser::{Action, ControlCode, parser::Parser};
use wezterm_term::Terminal;
pub(crate) struct StreamDecoder {
    decoder: Decoder,
    parser: Parser,
    graphics: Graphics,
    model: Option<Terminal>,
}
impl StreamDecoder {
    pub(crate) fn new(sources: super::Sources) -> Self {
        Self {
            decoder: encoding_rs::UTF_8.new_decoder(),
            parser: Parser::new(),
            graphics: Graphics::new(sources),
            model: None,
        }
    }
    pub(crate) fn append(&mut self, bytes: &[u8], finished: bool, stream: &mut RichText) {
        let mut text = String::from(core::mem::take(&mut stream.text));
        parse_stream(
            &mut self.decoder,
            &mut self.parser,
            bytes,
            finished,
            |action| match action {
                Action::Print('\u{80}'..='\u{9f}') => {}
                Action::Print(c) => text.push(c),
                Action::PrintString(value) => text.push_str(&value),
                Action::Control(ControlCode::HorizontalTab) => text.push('\t'),
                Action::Control(ControlCode::LineFeed) => text.push('\n'),
                Action::Control(ControlCode::CarriageReturn) => text.push('\r'),
                Action::Control(ControlCode::FormFeed) => text.push('\x0c'),
                graphic @ (Action::KittyImage(_) | Action::OperatingSystemCommand(_)) => {
                    if let Some(picture) = self.graphics.stream(graphic) {
                        Attachment::insert(&mut text, &mut stream.images, picture, 0);
                    }
                }
                graphic @ Action::Sixel(_) => {
                    let model = self.model.get_or_insert_with(|| {
                        emulation::emulator(
                            PtySize {
                                rows: 1,
                                cols: 1,
                                pixel_width: u16::MAX,
                                pixel_height: u16::MAX,
                            },
                            Box::new(std::io::sink()),
                        )
                    });
                    model.advance_bytes(b"\x1b[H\x1b[2J");
                    model.screen_mut().erase_scrollback();
                    if let Some(picture) = self.graphics.perform(model, graphic) {
                        Attachment::insert(&mut text, &mut stream.images, picture, 0);
                    }
                }
                Action::Control(_)
                | Action::DeviceControl(_)
                | Action::CSI(_)
                | Action::Esc(_)
                | Action::XtGetTcap(_) => {}
            },
        );
        stream.text = text.into();
    }
}
fn parse_stream(
    decoder: &mut Decoder,
    parser: &mut Parser,
    mut input: &[u8],
    finished: bool,
    mut emit: impl FnMut(Action),
) {
    let mut buffer = [0_u8; 8192];
    loop {
        let (result, consumed, written) =
            decoder.decode_to_utf8_without_replacement(input, &mut buffer, finished);
        let (read, remaining) = input.split_at(consumed);
        input = remaining;
        parser.parse(buffer.get(..written).unwrap(), &mut emit);
        match result {
            DecoderResult::InputEmpty => return,
            DecoderResult::OutputFull => {}
            DecoderResult::Malformed(1, 0)
                if let Some(&byte @ 0x80..=0x9f) = read.last()
                    && decoder.encoding() == encoding_rs::UTF_8 =>
            {
                parser.parse(&[byte], &mut emit);
            }
            DecoderResult::Malformed(_, _) => parser.parse("\u{fffd}".as_bytes(), &mut emit),
        }
    }
}
