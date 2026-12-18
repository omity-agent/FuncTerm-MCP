use alloc::sync::Arc;
use anyhow::{Context as _, Result};
use base64_turbo::STANDARD;
use bytestring::ByteString;
use core::fmt::Write as _;
use image::{ExtendedColorType, ImageEncoder as _, codecs::png::PngEncoder};
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) struct RichText {
    pub(crate) text: ByteString,
    pub(crate) images: Vec<Attachment>,
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) struct Attachment {
    pub(crate) offset: usize,
    cursor_rows: usize,
    pub(crate) picture: Arc<Picture>,
}
#[derive(Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) struct Picture {
    pub(crate) protocol: Protocol,
    pub(crate) raster: Arc<Raster>,
}
#[derive(Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) enum Protocol {
    Iterm(String),
    Kitty(String),
    Sixel(String),
}
#[derive(Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) enum Raster {
    Encoded(#[serde(with = "serde_bytes")] Vec<u8>),
    Pixels {
        width: u32,
        height: u32,
        alpha: bool,
        #[serde(with = "serde_bytes")]
        bytes: Vec<u8>,
    },
}
impl Raster {
    #[expect(
        clippy::pattern_type_mismatch,
        reason = "borrow image buffers while encoding"
    )]
    pub(crate) fn png(&self) -> Result<String> {
        let mut png = Vec::new();
        let encoder = PngEncoder::new(&mut png);
        match self {
            Self::Encoded(bytes) if bytes.starts_with(b"\x89PNG\r\n\x1a\n") => {
                return Ok(STANDARD.encode(bytes));
            }
            Self::Encoded(bytes) => {
                image::load_from_memory(bytes)?.write_with_encoder(encoder)?;
            }
            Self::Pixels {
                width,
                height,
                alpha,
                bytes,
            } => {
                let color = if *alpha {
                    ExtendedColorType::Rgba8
                } else {
                    ExtendedColorType::Rgb8
                };
                encoder.write_image(bytes, *width, *height, color)?;
            }
        }
        Ok(STANDARD.encode(&png))
    }
    #[expect(
        clippy::pattern_type_mismatch,
        reason = "reuse raw bytes for terminal replay"
    )]
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Encoded(bytes)
            | Self::Pixels {
                bytes,
                width: _,
                height: _,
                alpha: _,
            } => bytes,
        }
    }
}
impl Picture {
    #[expect(
        clippy::pattern_type_mismatch,
        reason = "borrow the protocol-specific replay header"
    )]
    pub(super) fn replay(&self, out: &mut String) {
        const CHUNK: usize = 3072;
        let mut buffer = [0; STANDARD.encoded_len(CHUNK)];
        let mut append = |output: &mut String, chunk: &[u8]| {
            let len = STANDARD.encode_slice(chunk, &mut buffer).unwrap();
            output.push_str(str::from_utf8(buffer.get(..len).unwrap()).unwrap());
        };
        match &self.protocol {
            Protocol::Sixel(sequence) => out.push_str(sequence),
            Protocol::Iterm(header) => {
                out.push_str(header);
                for chunk in self.raster.bytes().chunks(CHUNK) {
                    append(out, chunk);
                }
                out.push('\x07');
            }
            Protocol::Kitty(header) => {
                let mut prefix = header.as_str();
                let mut chunks = self.raster.bytes().chunks(CHUNK).peekable();
                while let Some(chunk) = chunks.next() {
                    let more = u8::from(chunks.peek().is_some());
                    write!(out, "\x1b_G{prefix}q=2,m={more};").unwrap();
                    append(out, chunk);
                    out.push_str("\x1b\\");
                    prefix = "";
                }
            }
        }
    }
}
impl Attachment {
    pub(super) fn in_document(&self, text: &str, base: usize) -> Self {
        let after = self.offset + '\u{fffc}'.len_utf8();
        let cursor_rows = text
            .get(after..)
            .unwrap()
            .bytes()
            .take(self.cursor_rows)
            .take_while(|byte| *byte == b'\n')
            .count();
        Self {
            offset: base + self.offset,
            cursor_rows,
            picture: Arc::clone(&self.picture),
        }
    }
    pub(crate) const fn next_text_offset(&self) -> usize {
        self.offset + '\u{fffc}'.len_utf8() + self.cursor_rows
    }
    pub(crate) fn insert(
        text: &mut String,
        images: &mut Vec<Self>,
        picture: Arc<Picture>,
        cursor_rows: usize,
    ) {
        images.push(Self {
            offset: text.len(),
            cursor_rows,
            picture,
        });
        text.push('\u{fffc}');
    }
}
impl RichText {
    pub(crate) fn skip(&mut self, bytes: usize) -> Result<()> {
        let suffix = self
            .text
            .get(bytes..)
            .context("output tokenizer returned an invalid UTF-8 boundary")?;
        self.text = self.text.slice_ref(suffix);
        self.images.retain_mut(|item| {
            if let Some(offset) = item.offset.checked_sub(bytes) {
                item.offset = offset;
                true
            } else {
                false
            }
        });
        Ok(())
    }
}
