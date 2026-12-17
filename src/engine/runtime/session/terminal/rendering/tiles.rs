use crate::runtime::protocol::{Attachment, Picture};
use alloc::sync::{Arc, Weak};
use anyhow::{Context as _, Result};
use std::collections::{HashMap, HashSet};
use wezterm_term::{
    Cell, Screen,
    image::{ImageCell, ImageData, ImageDataType},
};
struct Placement {
    picture: Arc<Picture>,
    cursor_rows: usize,
    marker: Weak<ImageData>,
}
#[derive(Default)]
pub(super) struct Placements {
    by_marker: HashMap<usize, Placement>,
    serial: u64,
}
impl Placements {
    pub(super) fn contains(&self, tile: &ImageCell) -> bool {
        self.by_marker
            .contains_key(&Arc::as_ptr(tile.image_data()).addr())
    }
    pub(super) fn projection(&self) -> impl FnMut(&ImageCell, &mut String, &mut Vec<Attachment>) {
        let mut seen = HashSet::new();
        move |tile, text, images| {
            let key = Arc::as_ptr(tile.image_data()).addr();
            if seen.insert(key)
                && let Some(placement) = self.by_marker.get(&key)
            {
                Attachment::insert(
                    text,
                    images,
                    Arc::clone(&placement.picture),
                    placement.cursor_rows,
                );
            }
        }
    }
    pub(super) fn bind(
        &mut self,
        screen: &mut Screen,
        row: usize,
        column: usize,
        source: &Arc<ImageData>,
        picture: Arc<Picture>,
        cursor_rows: usize,
    ) -> Result<()> {
        self.serial = self
            .serial
            .checked_add(1)
            .context("image placement id overflow")?;
        let identity = ImageDataType::new_single_frame(2, 1, self.serial.to_be_bytes().to_vec());
        let marker = Arc::new(ImageData::with_data(identity));
        for index in row..screen.scrollback_rows() {
            let mut cells = screen
                .line_mut(index)
                .cells_mut_for_attr_changes_only()
                .iter_mut()
                .skip(column);
            if !cells.next().is_some_and(|cell| mark(cell, source, &marker)) {
                break;
            }
            for cell in cells {
                if !mark(cell, source, &marker) {
                    break;
                }
            }
        }
        self.by_marker
            .retain(|_, entry| entry.marker.strong_count() > 0);
        self.by_marker.insert(
            Arc::as_ptr(&marker).addr(),
            Placement {
                marker: Arc::downgrade(&marker),
                picture,
                cursor_rows,
            },
        );
        Ok(())
    }
}
fn mark(cell: &mut Cell, source: &Arc<ImageData>, marker: &Arc<ImageData>) -> bool {
    let attrs = cell.attrs_mut();
    let Some(mut tiles) = attrs.images() else {
        return false;
    };
    let Some(tile) = tiles
        .iter_mut()
        .find(|tile| Arc::ptr_eq(source, tile.image_data()))
    else {
        return false;
    };
    let (left, top, right, bottom) = tile.padding();
    *tile = ImageCell::with_z_index(
        tile.top_left(),
        tile.bottom_right(),
        Arc::clone(marker),
        tile.z_index(),
        left,
        top,
        right,
        bottom,
        tile.image_id(),
        tile.placement_id(),
    );
    if tiles.len() == 1 {
        attrs.set_image(Box::new(tiles.pop().unwrap()));
    } else {
        attrs.clear_images();
        for layer in tiles {
            attrs.attach_image(Box::new(layer));
        }
    }
    true
}
