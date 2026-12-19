use super::{capture::CommandCapture, markers::ShellPrompt, rendering::CommandScreen};
use alloc::sync::Arc;
use anyhow::{Context as _, Result, ensure};
use parking_lot::Mutex;
pub(super) struct CaptureRegistry {
    title: String,
    current: Option<RegisteredCapture>,
}
struct RegisteredCapture {
    id: String,
    fences: super::CommandFences,
    frame_id: u32,
    capture: Arc<CommandCapture>,
    titles: TitleUpdates,
}
#[derive(Default)]
enum TitleUpdates {
    #[default]
    Live,
    AwaitingEnd,
    Deferred(String),
}
#[derive(Clone, Copy)]
pub(super) enum CaptureEnd {
    Marker,
    Prompt,
}
impl CaptureRegistry {
    pub(super) const fn new(title: String) -> Self {
        Self {
            title,
            current: None,
        }
    }
    pub(super) fn register<T>(
        &mut self,
        id: &str,
        fences: super::CommandFences,
        frame_id: u32,
        separate_output: bool,
        screen: Arc<Mutex<CommandScreen>>,
        submit: impl FnOnce(Arc<CommandCapture>) -> Result<T>,
    ) -> Result<T> {
        ensure!(
            self.current.is_none(),
            "terminal already has a registered command capture"
        );
        let capture = Arc::new(CommandCapture::new(
            self.title.clone(),
            separate_output,
            screen,
        ));
        let submitted = submit(Arc::clone(&capture))?;
        self.current = Some(RegisteredCapture {
            id: id.to_owned(),
            fences,
            frame_id,
            capture,
            titles: TitleUpdates::Live,
        });
        tracing::trace!(command_id = %id, "terminal command capture registered");
        Ok(submitted)
    }
    pub(super) fn fences(&self) -> Option<&super::CommandFences> {
        self.current.as_ref().map(|current| &current.fences)
    }
    pub(super) fn observe_prompt(&self, prompt: &ShellPrompt) {
        if let Some(current) = self.current.as_ref()
            && current.frame_id == prompt.frame_id
        {
            current.capture.observe_prompt(&prompt.cwd);
        }
    }
    pub(super) fn fail(&mut self, message: &str) {
        if let Some(current) = self.current.take() {
            current.capture.fail(message);
        }
    }
    pub(super) fn freeze(&mut self) -> Result<()> {
        if let Some(current) = self.current.as_ref() {
            current.capture.freeze()?;
        }
        self.current = None;
        Ok(())
    }
    pub(super) fn start(&mut self, id: &str) -> Result<()> {
        tracing::debug!(command_id = %id, "terminal command start marker");
        self.require(id)?.capture.start()
    }
    pub(super) fn finish(&mut self, id: &str, end: CaptureEnd) -> Result<()> {
        tracing::debug!(command_id = %id, "terminal command boundary");
        let current = self.require(id)?;
        if matches!(end, CaptureEnd::Marker)
            && let TitleUpdates::Deferred(title) = core::mem::take(&mut current.titles)
        {
            current.capture.update_title(&title);
        }
        self.title = current.capture.cancel()?;
        self.current = None;
        Ok(())
    }
    pub(super) fn title(&self) -> &str {
        &self.title
    }
    pub(super) fn request_interrupt(&mut self, id: &str) {
        if let Some(current) = self.current.as_mut()
            && current.id == id
            && matches!(current.titles, TitleUpdates::Live)
            && current.capture.request_interrupt()
        {
            current.titles = TitleUpdates::AwaitingEnd;
        }
    }
    pub(super) fn record_window_title(&mut self, title: String) {
        let Some(current) = self.current.as_mut() else {
            return;
        };
        if matches!(current.titles, TitleUpdates::Live) {
            if current.capture.update_title(&title) {
                self.title = title;
            }
        } else {
            current.titles = TitleUpdates::Deferred(title);
        }
    }
    fn require(&mut self, id: &str) -> Result<&mut RegisteredCapture> {
        self.current
            .as_mut()
            .filter(|current| current.id == id)
            .with_context(|| format!("terminal marker references unknown command {id}"))
    }
}
