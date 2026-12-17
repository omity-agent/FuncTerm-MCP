use super::graphics::{LIMIT, Source};
use super::layout::Dimensions;
use crate::runtime::protocol::{Protocol, Raster};
use alloc::sync::Arc;
use anyhow::{Context as _, Result, bail, ensure};
use std::collections::HashMap;
use wezterm_escape_parser::apc::{
    KittyImageData as Data, KittyImageDelete as Delete, KittyImageFormat as Format,
    KittyImageTransmit as Transmit,
};
#[derive(Default)]
pub(super) struct Catalog {
    entries: HashMap<(Option<u32>, Option<u32>), Asset>,
    bytes: usize,
}
#[derive(Clone)]
pub(super) struct Asset {
    format: String,
    content: Arc<Raster>,
    size: usize,
    pub(super) dimensions: Dimensions,
}
impl Asset {
    pub(super) fn source(&self, header: &str) -> Source {
        Source {
            protocol: Protocol::Kitty(format!("{header}{},", self.format)),
            raster: Some(Arc::clone(&self.content)),
        }
    }
    fn decode(transmit: &mut Transmit) -> Result<Self> {
        let Data::DirectBin(bytes) =
            core::mem::replace(&mut transmit.data, Data::DirectBin(vec![0; 4]))
        else {
            bail!("unassembled Kitty image")
        };
        let size = bytes.len();
        ensure!(size <= LIMIT, "Kitty image too large");
        let (format, dimensions, raster) = if transmit.format == Some(Format::Png) {
            ensure!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "invalid Kitty PNG");
            let dimensions = Dimensions::read(&bytes)?;
            ("f=100".to_owned(), dimensions, Raster::Encoded(bytes))
        } else {
            let width = transmit.width.context("missing Kitty width")?;
            let height = transmit.height.context("missing Kitty height")?;
            let alpha = transmit.format != Some(Format::Rgb);
            let channels = if alpha { 4_u64 } else { 3 };
            let expected = u64::from(width)
                .saturating_mul(u64::from(height))
                .saturating_mul(channels);
            ensure!(
                expected > 0 && usize::try_from(expected)? == bytes.len(),
                "invalid Kitty pixel count"
            );
            let bits = channels * 8;
            (
                format!("f={bits},s={width},v={height}"),
                Dimensions { width, height },
                Raster::Pixels {
                    width,
                    height,
                    alpha,
                    bytes,
                },
            )
        };
        transmit.width = Some(1);
        transmit.height = Some(1);
        transmit.format = Some(Format::Rgba);
        Ok(Self {
            format,
            content: Arc::new(raster),
            dimensions,
            size,
        })
    }
}
impl Catalog {
    pub(super) fn accept(&mut self, transmit: &mut Transmit) -> Result<Asset> {
        let key = (transmit.image_id, transmit.image_number);
        ensure!(
            key.0.is_none() || key.1.is_none(),
            "conflicting Kitty identifiers"
        );
        ensure!(
            transmit.image_id != Some(u32::MAX),
            "Kitty identifier outside supported range"
        );
        let asset = Asset::decode(transmit)?;
        if key != (None, None) {
            let previous = self.entries.get(&key).map_or(0, |item| item.size);
            let total = self.bytes - previous + asset.size;
            ensure!(total <= LIMIT, "Kitty storage budget exceeded");
            self.bytes = total;
            self.entries.insert(key, asset.clone());
        }
        Ok(asset)
    }
    pub(super) fn placement(&self, id: Option<u32>, number: Option<u32>) -> Option<&Asset> {
        self.entries.get(&(id, number))
    }
    pub(super) fn delete(&mut self, what: &Delete) {
        if matches!(*what, Delete::All { delete: true }) {
            self.entries.clear();
            self.bytes = 0;
        } else if let Delete::ByImageId {
            image_id,
            delete: true,
            placement_id: _,
        } = *what
            && let Some(item) = self.entries.remove(&(Some(image_id), None))
        {
            self.bytes -= item.size;
        }
    }
}
