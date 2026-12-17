use super::emulation::PtyResponder;
use crate::foundation::privileges::{
    ShellIdentity,
    medium::{LIMIT, Medium, Resource},
};
use alloc::{collections::VecDeque, sync::Arc};
use anyhow::{Result, bail, ensure};
use parking_lot::Mutex;
use std::io::Write as _;
use wezterm_escape_parser::apc::{
    KittyImageCompression, KittyImageData as Data, KittyImageFormat, KittyImageTransmit as Transmit,
};
struct CopyForReplay {
    resource: Resource,
    from_screen: bool,
    bytes: Vec<u8>,
}
#[derive(Clone)]
pub(in crate::engine::runtime::session) struct Sources {
    identity: Arc<ShellIdentity>,
    responder: Option<PtyResponder>,
    replay: Option<Arc<Mutex<VecDeque<CopyForReplay>>>>,
}
impl Sources {
    pub(in crate::engine::runtime::session::terminal) fn new(
        identity: ShellIdentity,
        responder: PtyResponder,
    ) -> Self {
        Self {
            identity: Arc::new(identity),
            responder: Some(responder),
            replay: None,
        }
    }
    pub(super) fn capture(&mut self, separate: bool) -> Self {
        self.replay = separate.then(Arc::default);
        Self {
            identity: Arc::clone(&self.identity),
            responder: None,
            replay: self.replay.clone(),
        }
    }
    fn read(&self, resource: Resource) -> Result<Vec<u8>> {
        let Some(cache) = self.replay.as_ref() else {
            return self.identity.load_graphic(&resource);
        };
        let from_screen = self.responder.is_some();
        let mut pending = cache.lock();
        if let Some(index) = pending
            .iter()
            .position(|copy| copy.from_screen != from_screen && copy.resource == resource)
        {
            return Ok(pending.remove(index).unwrap().bytes);
        }
        let bytes = self.identity.load_graphic(&resource)?;
        pending.push_back(CopyForReplay {
            resource,
            from_screen,
            bytes: bytes.clone(),
        });
        drop(pending);
        Ok(bytes)
    }
    pub(super) fn query(&mut self, transmit: &mut Transmit) -> Result<()> {
        if matches!(transmit.data, Data::Direct(_) | Data::DirectBin(_)) {
            return Ok(());
        }
        let source = core::mem::replace(&mut transmit.data, Data::DirectBin(Vec::new()));
        match self.external(source, transmit) {
            Ok(bytes) => transmit.data = Data::DirectBin(bytes),
            Err(error) => {
                if let Some(out) = self.responder.as_mut()
                    && let Some(id) = transmit.image_id
                {
                    write!(out, "\x1b_Gi={id};ENOENT:cannot load image\x1b\\")?;
                    out.flush()?;
                }
                return Err(error);
            }
        }
        Ok(())
    }
    pub(super) fn external(&self, data: Data, transmit: &Transmit) -> Result<Vec<u8>> {
        let (medium, name, offset, mut size) = match data {
            Data::File {
                path,
                data_offset,
                data_size,
            } => (Medium::File, path, data_offset, data_size),
            Data::TemporaryFile {
                path,
                data_offset,
                data_size,
            } => (Medium::Temporary, path, data_offset, data_size),
            Data::SharedMem {
                name,
                data_offset,
                data_size,
            } => (Medium::Shared, name, data_offset, data_size),
            Data::Direct(_) | Data::DirectBin(_) => bail!("expected external Kitty medium"),
        };
        if medium == Medium::Shared
            && size.is_none()
            && transmit.compression == KittyImageCompression::None
            && transmit.format != Some(KittyImageFormat::Png)
            && let (Some(w), Some(h)) = (transmit.width, transmit.height)
        {
            let channels = if transmit.format == Some(KittyImageFormat::Rgb) {
                3
            } else {
                4
            };
            size = Some(w.saturating_mul(h).saturating_mul(channels));
        }
        let bytes = self.read(Resource {
            medium,
            name,
            offset,
            size,
        })?;
        ensure!(bytes.len() <= LIMIT, "Kitty image too large");
        Ok(bytes)
    }
}
