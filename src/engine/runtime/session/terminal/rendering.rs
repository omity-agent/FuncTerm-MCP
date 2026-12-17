use super::emulation;
use anyhow::{Context as _, Result, ensure};
mod catalog;
mod graphics;
mod inline;
mod kitty;
mod layout;
mod sources;
mod streams;
mod tiles;
use crate::runtime::protocol::RichText;
use graphics::Graphics;
use portable_pty::PtySize;
pub(in crate::engine::runtime::session) use sources::Sources;
pub(in crate::engine::runtime::session) use streams::StreamDecoder;
use wezterm_escape_parser::{
    Action, CSI,
    csi::{Edit, EraseInDisplay},
    esc::{Esc, EscCode},
};
use wezterm_term::{CellRef, Line, StableRowIndex};
pub(super) struct CommandScreen {
    pub(super) model: wezterm_term::Terminal,
    start: Option<(StableRowIndex, usize)>,
    cached_output: Option<RichText>,
    graphics: Graphics,
}
impl CommandScreen {
    pub(super) fn capture_sources(&mut self, separate: bool) -> Sources {
        self.graphics.sources.capture(separate)
    }
    pub(super) fn new(size: PtySize, writer: emulation::PtyResponder, sources: Sources) -> Self {
        Self {
            model: emulation::emulator(size, Box::new(writer)),
            start: None,
            cached_output: None,
            graphics: Graphics::new(sources),
        }
    }
    pub(super) fn apply(&mut self, mut actions: Vec<Action>) {
        self.cached_output = None;
        let reset = matches!(
            actions.last(),
            Some(Action::Esc(Esc::Code(EscCode::FullReset)))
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
        if cleared
            && !self.model.is_alt_screen_active()
            && let Some(start) = self.start.as_mut()
        {
            *start = (*start).min((self.model.screen().visible_row_to_stable_row(0), 0));
        }
        if self.start.is_none() {
            self.model.screen_mut().erase_scrollback();
        }
    }
    pub(super) fn begin(&mut self) -> Result<()> {
        ensure!(
            self.start.is_none(),
            "terminal output region is already active"
        );
        let cursor = self.model.cursor_pos();
        self.cached_output = None;
        self.start = Some((
            self.model.screen().visible_row_to_stable_row(cursor.y),
            cursor.x,
        ));
        Ok(())
    }
    pub(super) fn contents(&mut self) -> Result<RichText> {
        let initial = self.start.context("terminal output region is not active")?;
        if let Some(output) = self.cached_output.as_ref() {
            return Ok(output.clone());
        }
        let start = if self.model.is_alt_screen_active() {
            (self.model.screen().phys_to_stable_row_index(0), 0)
        } else {
            initial.max((self.model.screen().phys_to_stable_row_index(0), 0))
        };
        let output = self.text(start, true);
        self.cached_output = Some(output.clone());
        Ok(output)
    }
    pub(super) fn finish(&mut self) -> Result<RichText> {
        let output = self.contents()?;
        self.start = None;
        self.cached_output = None;
        self.model.screen_mut().erase_scrollback();
        Ok(output)
    }
    pub(super) fn visible_contents(&mut self) -> RichText {
        self.text((self.model.screen().visible_row_to_stable_row(0), 0), false)
    }
    fn text(&mut self, start: (StableRowIndex, usize), join_wrapped: bool) -> RichText {
        let cursor = self.model.cursor_pos();
        let screen = self.model.screen_mut();
        let columns = screen.physical_cols;
        let cursor_row = screen.phys_row(cursor.y);
        let end = screen.phys_to_stable_row_index(screen.scrollback_rows());
        let physical = screen.stable_range(&(start.0..end));
        let first = physical.start;
        let mut output = String::new();
        let mut images = Vec::new();
        let mut project = self.graphics.placements.projection();
        let mut wrapped = false;
        let mut populated = 0;
        for row in physical {
            if row != first && !wrapped {
                output.push('\n');
            }
            let line = screen.line_mut(row);
            let from = if row == first { start.1 } else { 0 };
            let line_start = output.len();
            let cursor_column = if row == cursor_row { cursor.x } else { 0 };
            let mut cursor_end = line_start;
            for cell in line.visible_cells() {
                let column = cell.cell_index();
                if column < from {
                    continue;
                }
                if column >= columns {
                    break;
                }
                if let Some(tiles) = cell.attrs().images() {
                    for tile in tiles {
                        project(&tile, &mut output, &mut images);
                    }
                    if cell.str() == " " {
                        continue;
                    }
                }
                output.push_str(cell.str());
                if column < cursor_column {
                    cursor_end = output.len();
                }
            }
            wrapped = join_wrapped && line_wraps(line);
            let beyond_cursor = row > cursor_row || row == cursor_row && cursor.x == 0;
            let text = output.get(line_start..).unwrap();
            let trimmed_end = line_start + text.trim_end_matches(' ').len();
            if beyond_cursor && trimmed_end == line_start {
                output.truncate(line_start);
            } else if !wrapped {
                output.truncate(trimmed_end.max(cursor_end));
            }
            if output.len() > line_start {
                populated = output.len();
            }
        }
        output.truncate(populated);
        RichText {
            text: output.into(),
            images,
        }
    }
}
fn line_wraps(line: &mut Line) -> bool {
    let Some(cell) = line.visible_cells().last() else {
        return false;
    };
    cell.attrs().wrapped()
        || matches!(
            cell,
            CellRef::CellRef {
                cell_index: _,
                cell: _
            }
        ) && cell.width() > 1
            && line
                .cells_mut_for_attr_changes_only()
                .last()
                .is_some_and(|tail| tail.attrs().wrapped())
}
