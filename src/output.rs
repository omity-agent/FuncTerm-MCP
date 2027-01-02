mod index;
mod spool;
use self::index::Index;
use self::spool::Spool;
use crate::runtime::protocol::{Attachment, RichText};
use alloc::sync::Arc;
use anyhow::{Context as _, Result};
use core::sync::atomic::{AtomicUsize, Ordering};
use toktok::Tokenizer;

pub(crate) struct OutputStore {
    tokenizer: Tokenizer,
    cuts: Option<Vec<u64>>,
    files: Vec<Spool>,
    next: AtomicUsize,
}
impl OutputStore {
    pub(crate) fn new(encoding: &str, concurrency: usize) -> Result<Self> {
        let tokenizer = Tokenizer::builtin(encoding)
            .with_context(|| format!("failed to initialize output tokenizer {encoding}"))?;
        let cuts = (encoding == "embeddinggemma-2").then(|| tokenizer.vocab().cut_table());
        Ok(Self {
            tokenizer,
            cuts,
            files: core::iter::repeat_with(Spool::default)
                .take(concurrency.clamp(1, 16))
                .collect(),
            next: AtomicUsize::new(0),
        })
    }
    pub(crate) fn writer(self: &Arc<Self>) -> OutputWriter {
        let slot = self.next.fetch_add(1, Ordering::Relaxed) % self.files.len();
        OutputWriter {
            store: Arc::clone(self),
            spool: self.files.get(slot).cloned().unwrap(),
            index: Arc::default(),
            pending: String::new(),
            images: Vec::new(),
            scanned: 0,
        }
    }
    pub(crate) fn skip(&self, stream: &mut RichText, tokens: usize) -> Result<()> {
        if tokens != 0 {
            stream.skip(
                self.tokenizer
                    .truncate(stream.text.as_bytes(), tokens)
                    .bytes,
            )?;
        }
        Ok(())
    }
    fn boundary(&self, text: &str, scanned: usize) -> Option<usize> {
        let start = text.floor_char_boundary(scanned);
        let suffix = text.get(start..)?;
        let mut pairs = suffix.char_indices().rev();
        let (_, mut right) = pairs.next()?;
        pairs.find_map(|(i, left)| {
            let safe = self.cuts.as_ref().map_or_else(
                || {
                    !left.is_whitespace() && right == ' '
                        || matches!(left, '\r' | '\n') && !right.is_whitespace() && right != '/'
                        || left.is_ascii_alphabetic() && right.is_ascii_digit()
                        || left.is_ascii_digit() && right.is_ascii_alphabetic()
                },
                |cuts| {
                    let (Ok(a), Ok(b)) = (u8::try_from(left), u8::try_from(right)) else {
                        return false;
                    };
                    let key = usize::from(u16::from_be_bytes([a, b]));
                    left.is_ascii()
                        && right.is_ascii()
                        && cuts
                            .get(key >> 6_u32)
                            .is_some_and(|word| *word & (1_u64 << (key & 63)) != 0_u64)
                },
            );
            right = left;
            safe.then_some(start + i + left.len_utf8())
        })
    }
}
pub(crate) struct OutputWriter {
    store: Arc<OutputStore>,
    spool: Spool,
    index: Arc<Index>,
    pending: String,
    images: Vec<Attachment>,
    scanned: usize,
}
#[derive(Clone)]
pub(crate) struct OutputRef {
    spool: Spool,
    index: Arc<Index>,
    tail: RichText,
    pub(crate) tokens: usize,
}
impl OutputWriter {
    pub(crate) fn append(&mut self, text: &str, images: Vec<Attachment>) -> Result<()> {
        const TARGET: usize = 64 * 1024;
        for mut image in images {
            image.offset += self.pending.len();
            self.images.push(image);
        }
        self.pending.push_str(text);
        if self.pending.len() >= TARGET {
            if let Some(bytes) = self.store.boundary(&self.pending, self.scanned) {
                self.commit(bytes)?;
            } else {
                self.scanned = self.pending.len() - 1;
            }
        }
        Ok(())
    }
    fn commit(&mut self, bytes: usize) -> Result<()> {
        let count = self.images.partition_point(|image| image.offset < bytes);
        Arc::make_mut(&mut self.index).append(
            &self.spool,
            &self.store.tokenizer,
            self.pending.get(..bytes).unwrap(),
            self.images.split_at(count).0,
        )?;
        self.pending.drain(..bytes);
        self.images.drain(..count);
        for image in &mut self.images {
            image.offset -= bytes;
        }
        self.scanned = 0;
        Ok(())
    }
    pub(crate) fn snapshot(&mut self, visible: RichText, finished: bool) -> Result<OutputRef> {
        let tail = if finished {
            self.append(&visible.text, visible.images)?;
            self.commit(self.pending.len())?;
            RichText::default()
        } else if self.pending.is_empty() {
            visible
        } else {
            let mut text = self.pending.clone();
            let mut images = self.images.clone();
            for mut image in visible.images {
                image.offset += text.len();
                images.push(image);
            }
            text.push_str(&visible.text);
            RichText {
                text: text.into(),
                images,
            }
        };
        let tokens = self
            .index
            .tokens
            .checked_add(self.store.tokenizer.count(tail.text.as_bytes()))
            .context("output token count overflow")?;
        Ok(OutputRef {
            spool: self.spool.clone(),
            index: Arc::clone(&self.index),
            tokens,
            tail,
        })
    }
}
impl OutputRef {
    pub(crate) fn read(&self, store: &OutputStore, skip: usize) -> Result<RichText> {
        if skip >= self.tokens {
            return Ok(RichText::default());
        }
        let mut tail = self.tail.clone();
        store.skip(&mut tail, skip.saturating_sub(self.index.tokens))?;
        self.index.read(&self.spool, skip, tail)
    }
}
