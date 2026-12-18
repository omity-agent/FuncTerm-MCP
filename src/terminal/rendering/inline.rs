use super::graphics::{LIMIT, Source};
use super::layout::{Dimensions, MAX_CELLS};
use crate::runtime::protocol::{Protocol, Raster};
use anyhow::{Result, ensure};
use wezterm_escape_parser::{Action, OperatingSystemCommand as Osc, osc::ITermProprietary};
#[derive(Default)]
pub(super) struct Multipart(Option<Vec<u8>>);
impl Multipart {
    fn collect(&mut self, fields: &[Vec<u8>]) -> Result<Option<Osc>> {
        #[expect(
            clippy::pattern_type_mismatch,
            reason = "borrow multipart header fields without cloning"
        )]
        let Some(([code, field], rest)) = fields.split_first_chunk::<2>() else {
            return Ok(None);
        };
        if code != b"1337" {
            return Ok(None);
        }
        if let Some(header) = field.strip_prefix(b"MultipartFile=") {
            let mut file = b"File=".to_vec();
            file.extend_from_slice(header);
            for part in rest {
                file.push(b';');
                file.extend_from_slice(part);
            }
            file.push(b':');
            self.0 = Some(file);
        } else if let Some(data) = field.strip_prefix(b"FilePart=")
            && let Some(mut file) = self.0.take()
        {
            ensure!(
                file.len().saturating_add(data.len()) <= LIMIT,
                "iTerm2 transmission too large"
            );
            file.extend_from_slice(data);
            self.0 = Some(file);
        } else if field == b"FileEnd"
            && let Some(file) = self.0.take()
        {
            let params = core::iter::once(code.as_slice())
                .chain(file.split(|byte| *byte == b';'))
                .collect::<Vec<_>>();
            return Ok(Some(Osc::parse(&params)));
        }
        Ok(None)
    }
    pub(super) fn prepare(
        &mut self,
        mut osc: Box<Osc>,
        size: Option<wezterm_term::TerminalSize>,
    ) -> Result<Option<(Action, Option<Source>)>> {
        #[expect(
            clippy::pattern_type_mismatch,
            reason = "read multipart fields by reference"
        )]
        if let Osc::Unspecified(fields) = osc.as_ref()
            && let Some(file) = self.collect(fields)?
        {
            *osc = file;
        }
        #[expect(
            clippy::pattern_type_mismatch,
            reason = "temporarily extract the payload to format only the header"
        )]
        let source = if let Osc::ITermProprietary(ITermProprietary::File(file)) = osc.as_mut() {
            if !file.inline {
                return Ok(None);
            }
            ensure!(file.data.len() <= LIMIT, "iTerm2 file too large");
            let dimensions = Dimensions::read(&file.data)?;
            for dimension in [file.width, file.height] {
                use wezterm_escape_parser::osc::ITermDimension;
                match dimension {
                    ITermDimension::Automatic | ITermDimension::Percent(_) => (),
                    ITermDimension::Cells(n) => {
                        ensure!(
                            (1..=i64::from(MAX_CELLS)).contains(&n),
                            "invalid iTerm2 cell dimension"
                        );
                    }
                    ITermDimension::Pixels(n) => {
                        ensure!(
                            (1..=i64::from(u16::MAX)).contains(&n),
                            "invalid iTerm2 pixel dimension"
                        );
                    }
                }
            }
            let data = core::mem::take(&mut file.data);
            let header = format!("\x1b]1337;{file}");
            if let Some(screen) = size {
                dimensions.inline(file, screen)?;
            }
            Some(Source {
                protocol: Protocol::Iterm(header),
                raster: Some(alloc::sync::Arc::new(Raster::Encoded(data))),
            })
        } else {
            None
        };
        Ok(Some((Action::OperatingSystemCommand(osc), source)))
    }
}
