use super::spool::{Position, Spool};
use crate::runtime::protocol::{Attachment, RichText};
use anyhow::{Context as _, Result};
use toktok::Tokenizer;

#[derive(Clone, Default)]
pub(super) struct Index {
    blocks: Vec<Block>,
    pictures: Vec<(usize, Position)>,
    pub(super) tokens: usize,
    bytes: usize,
}
#[derive(Clone)]
struct Block {
    token: usize,
    byte: usize,
    text: Position,
    widths: Position,
}

impl Index {
    pub(super) fn append(
        &mut self,
        spool: &Spool,
        tokenizer: &Tokenizer,
        text: &str,
        images: &[Attachment],
    ) -> Result<()> {
        const GROUP: usize = 16 * 1024;
        if text.is_empty() {
            return Ok(());
        }
        let end = self
            .bytes
            .checked_add(text.len())
            .context("output byte count overflow")?;
        let mut pictures = Vec::with_capacity(images.len());
        for image in images {
            pictures.push((self.bytes + image.offset, spool.store(image)?));
        }
        let mut blocks = Vec::new();
        let mut byte = 0;
        let mut token = self.tokens;
        let mut from = 0;
        let mut widths = Vec::new();
        u32::try_from(text.len()).context("token span exceeds tokenizer offset range")?;
        let (_, offsets) = tokenizer.encode_with_offsets(text.as_bytes());
        for &offset in offsets.iter().skip(1) {
            let raw = usize::try_from(offset)?;
            let boundary = text.floor_char_boundary(raw);
            widths.push(u32::try_from(boundary - byte)?);
            byte = boundary;
            if byte == text.len() || (widths.len() >= GROUP && byte == raw) {
                blocks.push(Block {
                    byte: self.bytes + from,
                    token,
                    text: spool.append(text.as_bytes().get(from..byte).unwrap())?,
                    widths: spool.store(&widths)?,
                });
                token += widths.len();
                widths.clear();
                from = byte;
            }
        }
        anyhow::ensure!(from == text.len(), "incomplete output token index");
        self.tokens = token;
        self.bytes = end;
        self.pictures.extend(pictures);
        self.blocks.extend(blocks);
        Ok(())
    }
    pub(super) fn read(&self, spool: &Spool, skip: usize, tail: RichText) -> Result<RichText> {
        if skip >= self.tokens {
            return Ok(tail);
        }
        let first = self.blocks.partition_point(|block| block.token <= skip) - 1;
        let (head, rest) = self.blocks.split_at(first).1.split_first().unwrap();
        let within = if skip == head.token {
            0
        } else {
            let widths: Vec<u32> = spool.load(head.widths)?;
            usize::try_from(widths.iter().take(skip - head.token).sum::<u32>())?
        };
        let start = head.byte + within;
        let mut text = String::with_capacity(self.bytes - start + tail.text.len());
        spool.read_text(head.text, within, &mut text)?;
        for block in rest {
            spool.read_text(block.text, 0, &mut text)?;
        }
        let mut images = Vec::new();
        let first_image = self.pictures.partition_point(|entry| entry.0 < start);
        for &(offset, position) in self.pictures.iter().skip(first_image) {
            let mut image: Attachment = spool.load(position)?;
            image.offset = offset - start;
            images.push(image);
        }
        for mut image in tail.images {
            image.offset += text.len();
            images.push(image);
        }
        text.push_str(&tail.text);
        Ok(RichText {
            text: text.into(),
            images,
        })
    }
}
