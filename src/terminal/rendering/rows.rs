use super::Graphics;
use crate::runtime::protocol::RichText;
use std::collections::HashSet;
use wezterm_term::{CellRef, Line, StableRowIndex, Terminal};

#[derive(Clone, Default)]
pub(super) struct Flow {
    breaks: usize,
    seen: HashSet<u64>,
}
impl Flow {
    pub(super) fn project(
        &mut self,
        model: &mut Terminal,
        graphics: &Graphics,
        start: (StableRowIndex, usize),
        end: usize,
        join_wrapped: bool,
    ) -> RichText {
        let cursor = model.cursor_pos();
        let screen = model.screen_mut();
        let columns = screen.physical_cols;
        let cursor_row = screen.phys_row(cursor.y);
        let first = screen.stable_row_to_phys(start.0).unwrap();
        let mut output = String::new();
        let mut images = Vec::new();
        let mut project = graphics.placements.projection(&mut self.seen);
        let mut populated = 0;
        for row in first..end {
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
            let wrapped = join_wrapped && line_wraps(line);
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
            if !wrapped {
                output.push('\n');
            }
        }
        let trailing = output.len() - populated;
        output.truncate(populated);
        if populated > 0 && self.breaks != 0 {
            output.insert_str(0, &"\n".repeat(self.breaks));
            for image in &mut images {
                image.offset += self.breaks;
            }
            self.breaks = 0;
        }
        self.breaks += trailing;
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
