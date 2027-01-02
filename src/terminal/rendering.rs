use super::emulation;
use anyhow::{Context as _, Result, ensure};
mod catalog;
mod graphics;
mod inline;
mod kitty;
use graphics::layout;
mod rows;
mod sources;
mod streams;
use crate::output::{OutputRef, OutputStore, OutputWriter};
use crate::runtime::protocol::RichText;
use alloc::sync::Arc;
use graphics::Graphics;
use portable_pty::PtySize;
use rows::Flow;
pub(crate) use sources::Sources;
pub(crate) use streams::StreamDecoder;
use wezterm_escape_parser::{
    Action, CSI,
    csi::{Edit, EraseInDisplay},
    esc::{Esc, EscCode},
};
use wezterm_term::StableRowIndex;
struct Region {
    start: (StableRowIndex, usize),
    flow: Flow,
    store: Arc<OutputStore>,
    writer: OutputWriter,
}
pub(super) struct CommandScreen {
    pub(super) model: wezterm_term::Terminal,
    region: Option<Region>,
    cached_output: Option<OutputRef>,
    graphics: Graphics,
}
impl CommandScreen {
    pub(super) fn capture_sources(&mut self, separate: bool) -> Sources {
        self.graphics.sources.capture(separate)
    }
    pub(super) fn new(size: PtySize, writer: emulation::PtyResponder, sources: Sources) -> Self {
        Self {
            model: emulation::emulator(size, Box::new(writer)),
            region: None,
            cached_output: None,
            graphics: Graphics::new(sources),
        }
    }
    pub(super) fn apply(&mut self, mut actions: Vec<Action>) -> Result<()> {
        self.cached_output = None;
        let reset = matches!(
            actions.last(),
            Some(Action::Esc(Esc::Code(EscCode::FullReset)))
        );
        let erase_history = reset
            || matches!(
                actions.last(),
                Some(Action::CSI(CSI::Edit(Edit::EraseInDisplay(
                    EraseInDisplay::EraseScrollback
                ))))
            );
        let cleared = reset
            || matches!(
                actions.last(),
                Some(Action::CSI(CSI::Edit(Edit::EraseInDisplay(
                    EraseInDisplay::EraseDisplay
                ))))
            );
        if matches!(
            actions.last(),
            Some(Action::KittyImage(_) | Action::Sixel(_) | Action::OperatingSystemCommand(_))
        ) {
            let special = actions.pop().unwrap();
            if !actions.is_empty() {
                self.model.perform_actions(actions);
            }
            drop(self.graphics.perform(&mut self.model, special));
        } else {
            self.model.perform_actions(actions);
        }
        let Some(region) = self.region.as_mut() else {
            self.model.screen_mut().erase_scrollback();
            return Ok(());
        };
        if self.model.is_alt_screen_active() {
            return Ok(());
        }
        let screen = self.model.screen();
        let visible = screen.visible_row_to_stable_row(0);
        if erase_history {
            region.flow = Flow::default();
            region.writer = region.store.writer();
        }
        if cleared {
            region.start = region.start.min((visible, 0));
        }
        region.start = region.start.max((screen.phys_to_stable_row_index(0), 0));
        let end = screen.phys_row(0);
        if end >= 256 && region.start.0 < visible {
            let stable =
                region
                    .flow
                    .project(&mut self.model, &self.graphics, region.start, end, true);
            region.writer.append(&stable.text, stable.images)?;
            region.start = (visible, 0);
            self.model.screen_mut().erase_scrollback();
        }
        Ok(())
    }
    pub(super) fn begin(&mut self, store: Arc<OutputStore>) -> Result<()> {
        ensure!(
            self.region.is_none(),
            "terminal output region is already active"
        );
        let cursor = self.model.cursor_pos();
        self.cached_output = None;
        self.region = Some(Region {
            start: (
                self.model.screen().visible_row_to_stable_row(cursor.y),
                cursor.x,
            ),
            flow: Flow::default(),
            writer: store.writer(),
            store,
        });
        Ok(())
    }
    pub(super) fn contents(&mut self) -> Result<OutputRef> {
        if let Some(output) = self.cached_output.as_ref() {
            return Ok(output.clone());
        }
        let output = self.snapshot(false)?;
        self.cached_output = Some(output.clone());
        Ok(output)
    }
    fn snapshot(&mut self, finished: bool) -> Result<OutputRef> {
        let region = self
            .region
            .as_mut()
            .context("terminal output region is not active")?;
        let screen = self.model.screen();
        let end = screen.scrollback_rows();
        if self.model.is_alt_screen_active() {
            let start = (screen.phys_to_stable_row_index(0), 0);
            let visible =
                Flow::default().project(&mut self.model, &self.graphics, start, end, true);
            return region.store.writer().snapshot(visible, finished);
        }
        let tail =
            region
                .flow
                .clone()
                .project(&mut self.model, &self.graphics, region.start, end, true);
        region.writer.snapshot(tail, finished)
    }
    pub(super) fn finish(&mut self) -> Result<OutputRef> {
        let output = self.snapshot(true)?;
        self.region = None;
        self.cached_output = None;
        self.model.screen_mut().erase_scrollback();
        Ok(output)
    }
    pub(super) fn visible_contents(&mut self) -> RichText {
        let screen = self.model.screen();
        let start = (screen.visible_row_to_stable_row(0), 0);
        let end = screen.scrollback_rows();
        Flow::default().project(&mut self.model, &self.graphics, start, end, false)
    }
}
