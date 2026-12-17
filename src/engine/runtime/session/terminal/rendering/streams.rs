use super::{emulation, graphics::Graphics};
use crate::runtime::protocol::{Attachment, RichText};
use portable_pty::PtySize;
use wezterm_escape_parser::{Action, ControlCode, parser::Parser};
use wezterm_term::Terminal;
pub(in crate::engine::runtime::session) struct StreamDecoder {
    parser: Parser,
    graphics: Graphics,
    model: Option<Terminal>,
}
impl StreamDecoder {
    pub(in crate::engine::runtime::session) fn new(sources: super::Sources) -> Self {
        Self {
            parser: Parser::new(),
            graphics: Graphics::new(sources),
            model: None,
        }
    }
    pub(in crate::engine::runtime::session) fn append(
        &mut self,
        decoded: &str,
        stream: &mut RichText,
    ) {
        let mut text = String::from(core::mem::take(&mut stream.text));
        self.parser
            .parse(decoded.as_bytes(), |action| match action {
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
            });
        stream.text = text.into();
    }
}
