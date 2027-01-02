use super::rendering::CommandScreen;
use crate::output::{OutputRef, OutputStore};
use crate::runtime::protocol::RichText;
use alloc::sync::Arc;
use anyhow::Result;
use parking_lot::Mutex;
pub(super) enum RenderedOutput {
    Pending(Arc<Mutex<CommandScreen>>, Arc<OutputStore>),
    Active(Arc<Mutex<CommandScreen>>),
    Frozen(OutputRef),
}
impl RenderedOutput {
    #[expect(
        clippy::pattern_type_mismatch,
        reason = "borrow the pending screen while advancing the capture state"
    )]
    pub(super) fn start(&mut self) -> Result<()> {
        let Self::Pending(screen, store) = self else {
            anyhow::bail!("terminal output capture is not pending");
        };
        screen.lock().begin(Arc::clone(store))?;
        *self = Self::Active(Arc::clone(screen));
        Ok(())
    }
    pub(super) fn contents(&self) -> Result<OutputRef> {
        #[expect(
            clippy::pattern_type_mismatch,
            reason = "borrow the live screen or frozen output without moving it"
        )]
        match self {
            Self::Pending(_, store) => store.writer().snapshot(RichText::default(), false),
            Self::Active(screen) => screen.lock().contents(),
            Self::Frozen(output) => Ok(output.clone()),
        }
    }
    #[expect(
        clippy::pattern_type_mismatch,
        reason = "borrow the active screen before replacing it with its frozen output"
    )]
    pub(super) fn finish(&mut self) -> Result<()> {
        let output = match self {
            Self::Pending(_, store) => store.writer().snapshot(RichText::default(), true)?,
            Self::Active(screen) => screen.lock().finish()?,
            Self::Frozen(_) => return Ok(()),
        };
        *self = Self::Frozen(output);
        Ok(())
    }
}
