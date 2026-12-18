use super::catalog::Catalog;
use super::graphics::{LIMIT, Source};
use super::layout::MAX_CELLS;
use anyhow::{Result, bail, ensure};
use wezterm_escape_parser::{
    Action, KittyImage as Command,
    apc::{
        KittyImageCompression as Compression, KittyImageData as Data,
        KittyImagePlacement as Placement, KittyImageTransmit as Transmit,
        KittyImageVerbosity as Verbosity,
    },
};
#[derive(Default)]
pub(super) struct Kitty {
    catalog: Catalog,
    pending: Option<(Command, Vec<u8>)>,
}
const fn transfer(cmd: &mut Command) -> Option<&mut Transmit> {
    #[expect(
        clippy::pattern_type_mismatch,
        reason = "access the common transfer fields in place"
    )]
    if let Command::TransmitData {
        transmit,
        verbosity: _,
    }
    | Command::TransmitDataAndDisplay {
        transmit,
        placement: _,
        verbosity: _,
    } = cmd
    {
        Some(transmit)
    } else {
        None
    }
}
impl Kitty {
    fn assemble(
        &mut self,
        mut command: Command,
        sources: &super::Sources,
    ) -> Result<Option<Command>> {
        let Some(transmit) = transfer(&mut command) else {
            return Ok(Some(command));
        };
        let prior = self.pending.take();
        let data = core::mem::replace(&mut transmit.data, Data::DirectBin(Vec::new()));
        let more = transmit.more_data_follows;
        let (mut first, mut bytes) = if let Data::Direct(encoded) = data {
            let (header, mut decoded) = prior.unwrap_or_else(|| (command, Vec::new()));
            ensure!(
                encoded.len() <= LIMIT
                    && decoded.len().saturating_add(encoded.len().div_ceil(4) * 3) <= LIMIT,
                "Kitty transmission too large"
            );
            base64_turbo::STANDARD.decode_vec(encoded, &mut decoded)?;
            (header, decoded)
        } else {
            ensure!(
                !more && prior.is_none(),
                "only direct Kitty data can be chunked"
            );
            let binary = sources.external(data, transmit)?;
            (command, binary)
        };
        if more {
            self.pending = Some((first, bytes));
            return Ok(None);
        }
        let target = transfer(&mut first).unwrap();
        if target.compression == Compression::Deflate {
            bytes = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&bytes, LIMIT)
                .map_err(|error| {
                    anyhow::anyhow!("invalid or oversized Kitty zlib data: {error}")
                })?;
            target.compression = Compression::None;
        }
        target.more_data_follows = false;
        target.data = Data::DirectBin(bytes);
        Ok(Some(first))
    }
    pub(super) fn prepare(
        &mut self,
        command: Command,
        sources: &mut super::Sources,
        size: Option<wezterm_term::TerminalSize>,
    ) -> Result<Option<(Action, Option<Source>)>> {
        let Some(mut complete) = self.assemble(command, sources)? else {
            return Ok(None);
        };
        #[expect(
            clippy::pattern_type_mismatch,
            reason = "inspect the action without copying its payload"
        )]
        let source = match &mut complete {
            Command::Query { transmit } => {
                sources.query(transmit)?;
                None
            }
            Command::TransmitDataAndDisplay {
                transmit,
                placement,
                verbosity: _,
            } => {
                let control = header(placement)?;
                let asset = self.catalog.accept(transmit)?;
                if let Some(screen) = size {
                    asset.dimensions.kitty(placement, screen)?;
                }
                Some(asset.source(&control))
            }
            Command::Display {
                placement,
                image_id,
                image_number,
                verbosity: _,
            } => {
                let control = header(placement)?;
                let asset = self.catalog.placement(*image_id, *image_number);
                if let (Some(item), Some(screen)) = (asset, size) {
                    item.dimensions.kitty(placement, screen)?;
                }
                asset.map(|item| item.source(&control))
            }
            Command::TransmitData {
                transmit,
                verbosity: _,
            } => {
                self.catalog.accept(transmit)?;
                None
            }
            Command::Delete { what, verbosity: _ } => {
                self.catalog.delete(what);
                None
            }
            Command::TransmitFrame {
                transmit: _,
                frame: _,
                verbosity: _,
            }
            | Command::ComposeFrame {
                frame: _,
                verbosity: _,
            } => bail!("Kitty animation is not supported"),
        };
        Ok(Some((Action::KittyImage(Box::new(complete)), source)))
    }
}
fn header(placement: &Placement) -> Result<String> {
    ensure!(
        placement
            .columns
            .is_none_or(|n| (1..=MAX_CELLS).contains(&n))
            && placement.rows.is_none_or(|n| (1..=MAX_CELLS).contains(&n)),
        "invalid Kitty placement dimensions"
    );
    let mut layout = placement.clone();
    layout.placement_id = None;
    let display = Command::Display {
        image_id: None,
        image_number: None,
        placement: layout,
        verbosity: Verbosity::Verbose,
    }
    .to_string();
    Ok(format!(
        "{},",
        display.trim_start_matches("\x1b_G").replace("a=p", "a=T")
    ))
}
#[expect(
    clippy::pattern_type_mismatch,
    reason = "select the newly drawn layer without cloning its image data"
)]
pub(super) fn target(command: &Action) -> Option<(Option<u32>, Option<u32>, i32)> {
    let Action::KittyImage(image) = command else {
        return None;
    };
    let (id, placement) = if let Command::TransmitDataAndDisplay {
        transmit,
        placement,
        verbosity: _,
    } = image.as_ref()
    {
        (transmit.image_id, placement)
    } else if let Command::Display {
        image_id,
        placement,
        image_number: _,
        verbosity: _,
    } = image.as_ref()
    {
        (*image_id, placement)
    } else {
        return None;
    };
    Some((id, placement.placement_id, placement.z_index.unwrap_or(0)))
}
