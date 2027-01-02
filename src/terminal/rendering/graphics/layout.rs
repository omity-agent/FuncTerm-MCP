use anyhow::{Result, ensure};
use image::{ExtendedColorType, ImageEncoder as _, codecs::png::PngEncoder};
use std::sync::LazyLock;
use wezterm_escape_parser::{
    apc::KittyImagePlacement,
    osc::{ITermDimension, ITermFileData},
};
use wezterm_term::TerminalSize;
pub(in crate::terminal::rendering) const MAX_CELLS: u32 = 4096;
#[derive(Clone, Copy)]
pub(in crate::terminal::rendering) struct Dimensions {
    pub(in crate::terminal::rendering) width: u32,
    pub(in crate::terminal::rendering) height: u32,
}
impl Dimensions {
    pub(in crate::terminal::rendering) fn read(bytes: &[u8]) -> Result<Self> {
        let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()?
            .into_dimensions()?;
        ensure!(width != 0 && height != 0, "invalid image dimensions");
        Ok(Self { width, height })
    }
    fn scaled(self, width: u64, height: u64) -> (u64, u64) {
        let w = u64::from(self.width);
        let h = u64::from(self.height);
        if width * h <= height * w {
            (width, (width * h).div_euclid(w).max(1))
        } else {
            ((height * w).div_euclid(h).max(1), height)
        }
    }
    pub(in crate::terminal::rendering) fn inline(
        self,
        file: &mut ITermFileData,
        size: TerminalSize,
    ) -> Result<()> {
        static PIXEL: LazyLock<Vec<u8>> = LazyLock::new(|| {
            let mut bytes = Vec::new();
            PngEncoder::new(&mut bytes)
                .write_image(&[0], 1, 1, ExtendedColorType::L8)
                .unwrap();
            bytes
        });
        let cell_width = size.pixel_width.div_euclid(size.cols);
        let cell_height = size.pixel_height.div_euclid(size.rows);
        let width = file
            .width
            .to_pixels(cell_width, size.cols)
            .map(u64::try_from)
            .transpose()?;
        let height = file
            .height
            .to_pixels(cell_height, size.rows)
            .map(u64::try_from)
            .transpose()?;
        let (w, h) = match (width, height) {
            (None, None) => self.scaled(
                u64::from(self.width).min(u64::try_from(size.pixel_width)?),
                u64::from(self.height).min(u64::try_from(size.pixel_height)?),
            ),
            (Some(w), Some(h)) if !file.preserve_aspect_ratio => (w, h),
            (Some(w), _) => self.scaled(w, u64::try_from(cell_height)? * u64::from(MAX_CELLS)),
            (None, Some(h)) => self.scaled(u64::try_from(cell_width)? * u64::from(MAX_CELLS), h),
        };
        ensure!(w > 0 && h > 0, "empty iTerm2 display area");
        file.width =
            ITermDimension::Pixels(i64::try_from(w.min(u64::try_from(size.pixel_width)?))?);
        file.height = ITermDimension::Pixels(i64::try_from(h)?);
        file.preserve_aspect_ratio = false;
        file.data.clone_from(&PIXEL);
        Ok(())
    }
    pub(in crate::terminal::rendering) fn kitty(
        self,
        placement: &mut KittyImagePlacement,
        size: TerminalSize,
    ) -> Result<()> {
        let available_width = self
            .width
            .saturating_sub(placement.x.take().unwrap_or_default());
        let available_height = self
            .height
            .saturating_sub(placement.y.take().unwrap_or_default());
        let width = placement
            .w
            .take()
            .unwrap_or(available_width)
            .min(available_width);
        let height = placement
            .h
            .take()
            .unwrap_or(available_height)
            .min(available_height);
        ensure!(width > 0 && height > 0, "empty Kitty crop");
        let cell_width = u32::try_from(size.pixel_width.div_euclid(size.cols))?;
        let cell_height = u32::try_from(size.pixel_height.div_euclid(size.rows))?;
        let columns = placement
            .columns
            .unwrap_or_else(|| width.div_ceil(cell_width));
        placement.columns = Some(columns.min(u32::try_from(size.cols)?));
        placement
            .rows
            .get_or_insert_with(|| height.div_ceil(cell_height).min(MAX_CELLS));
        Ok(())
    }
}
