pub(super) mod layout;
mod tiles;
use self::tiles::Placements;
use super::{inline::Multipart, kitty::Kitty};
pub(super) use crate::foundation::privileges::medium::LIMIT;
use crate::runtime::protocol::{Picture, Protocol, Raster};
use alloc::sync::Arc;
use anyhow::{Context as _, Result, ensure};
use core::fmt::Write as _;
use wezterm_escape_parser::{Action, SixelData};
use wezterm_term::{Terminal, TerminalSize, image::ImageDataType};
pub(super) struct Source {
    pub(super) protocol: Protocol,
    pub(super) raster: Option<Arc<Raster>>,
}
pub(super) struct Graphics {
    pub(super) sources: super::Sources,
    kitty: Kitty,
    multipart: Multipart,
    pub(super) placements: Placements,
}
impl Graphics {
    pub(super) fn new(sources: super::Sources) -> Self {
        Self {
            sources,
            kitty: Kitty::default(),
            multipart: Multipart::default(),
            placements: Placements::default(),
        }
    }
    fn prepare(
        &mut self,
        action: Action,
        size: Option<TerminalSize>,
    ) -> Result<Option<(Action, Option<Source>)>> {
        match action {
            Action::KittyImage(cmd) => self.kitty.prepare(*cmd, &mut self.sources, size),
            Action::OperatingSystemCommand(osc) => self.multipart.prepare(osc, size),
            Action::Sixel(sixel) => {
                let (width, height) = sixel.dimensions();
                ensure!(
                    width.saturating_mul(height).saturating_mul(4) <= u32::try_from(LIMIT)?,
                    "Sixel RGBA payload exceeds transfer limit"
                );
                let mut budget = LIMIT;
                for item in &sixel.data {
                    if let &SixelData::Repeat {
                        repeat_count,
                        data: _,
                    } = item
                    {
                        budget = budget
                            .checked_sub(usize::try_from(repeat_count)?)
                            .context("Sixel repeat limit exceeded")?;
                    }
                }
                let mut sequence = String::new();
                write!(sequence, "{sixel}\x1b\\")?;
                Ok(Some((
                    Action::Sixel(sixel),
                    Some(Source {
                        protocol: Protocol::Sixel(sequence),
                        raster: None,
                    }),
                )))
            }
            other @ (Action::Print(_)
            | Action::PrintString(_)
            | Action::Control(_)
            | Action::DeviceControl(_)
            | Action::CSI(_)
            | Action::Esc(_)
            | Action::XtGetTcap(_)) => Ok(Some((other, None))),
        }
    }
    pub(super) fn stream(&mut self, action: Action) -> Option<Arc<Picture>> {
        match self.prepare(action, None) {
            Ok(Some((
                _,
                Some(Source {
                    protocol,
                    raster: Some(raster),
                }),
            ))) => Some(Arc::new(Picture { protocol, raster })),
            Ok(_) => None,
            Err(error) => {
                tracing::warn!(%error,"ignored invalid stream image");
                None
            }
        }
    }
    pub(super) fn perform(&mut self, model: &mut Terminal, action: Action) -> Option<Arc<Picture>> {
        match self.paint(model, action) {
            Ok(image) => image,
            Err(error) => {
                tracing::warn!(%error,"ignored invalid terminal image");
                None
            }
        }
    }
    fn paint(&mut self, model: &mut Terminal, action: Action) -> Result<Option<Arc<Picture>>> {
        let Some((command, source)) = self.prepare(action, Some(model.get_size()))? else {
            return Ok(None);
        };
        let target = super::kitty::target(&command);
        let cursor = model.cursor_pos();
        let start = model.screen().visible_row_to_stable_row(cursor.y);
        model.perform_actions(vec![command]);
        let Some(Source { protocol, raster }) = source else {
            return Ok(None);
        };
        let end = model
            .screen()
            .visible_row_to_stable_row(model.cursor_pos().y);
        let cursor_rows = usize::try_from(end - start).context("image moved cursor backwards")?;
        let screen = model.screen_mut();
        let row = screen
            .stable_row_to_phys(start)
            .context("image outside screen")?;
        let cells = screen
            .line_mut(row)
            .get_cell(cursor.x)
            .context("image cell missing")?
            .attrs()
            .images()
            .context("image not rendered")?;
        let cell = cells
            .iter()
            .filter(|tile| !self.placements.contains(tile))
            .find(|tile| match target {
                Some((id, placement, layer)) => {
                    id.is_none_or(|value| tile.image_id() == Some(value))
                        && tile.placement_id() == placement
                        && tile.z_index() == layer
                }
                None => tile.image_id().is_none(),
            })
            .context("image placement missing")?;
        let data = cell.image_data();
        let bitmap = if let Some(encoded) = raster {
            encoded
        } else {
            let pixels = data.data();
            #[expect(
                clippy::pattern_type_mismatch,
                reason = "borrow pixel data behind the image lock"
            )]
            let ImageDataType::Rgba8 {
                data: bytes,
                width,
                height,
                hash: _,
            } = &*pixels
            else {
                anyhow::bail!("expected RGBA pixels")
            };
            let copied = Raster::Pixels {
                width: *width,
                height: *height,
                alpha: true,
                bytes: bytes.clone(),
            };
            drop(pixels);
            Arc::new(copied)
        };
        let picture = Arc::new(Picture {
            protocol,
            raster: bitmap,
        });
        self.placements.bind(
            screen,
            row,
            cursor.x,
            data,
            Arc::clone(&picture),
            cursor_rows,
        )?;
        Ok(Some(picture))
    }
}
