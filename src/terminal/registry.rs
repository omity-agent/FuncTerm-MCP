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
    input: InputState,
}
enum InputState {
    Live,
    AfterCtrlC { deferred_title: Option<String> },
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
            input: InputState::Live,
        });
        tracing::trace!(command_id = %id, "terminal command capture registered");
        Ok(submitted)
    }
    pub(super) fn fences(&self) -> Option<&super::CommandFences> {
        self.current.as_ref().map(|current| &current.fences)
    }
    pub(super) fn observe_prompt(&mut self, prompt: &ShellPrompt) -> Result<()> {
        if let Some(current) = self.current.as_ref()
            && current.frame_id == prompt.frame_id
            && matches!(current.input, InputState::AfterCtrlC { deferred_title: _ })
        {
            self.title = current.capture.finish(Some(prompt.cwd.clone()))?;
            self.current = None;
        }
        Ok(())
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
    pub(super) fn finish(&mut self, id: &str) -> Result<()> {
        tracing::debug!(command_id = %id, "terminal command boundary");
        let current = self.require(id)?;
        if let InputState::AfterCtrlC {
            deferred_title: Some(title),
        } = core::mem::replace(&mut current.input, InputState::Live)
        {
            current.capture.update_title(&title);
        }
        self.title = current.capture.finish(None)?;
        self.current = None;
        Ok(())
    }
    pub(super) fn title(&self) -> &str {
        &self.title
    }
    pub(super) fn note_ctrl_c(&mut self, id: &str) {
        if let Some(current) = self.current.as_mut()
            && current.id == id
            && matches!(current.input, InputState::Live)
        {
            current.input = InputState::AfterCtrlC {
                deferred_title: None,
            };
        }
    }
    pub(super) fn record_window_title(&mut self, title: String) {
        let Some(current) = self.current.as_mut() else {
            return;
        };
        match current.input {
            InputState::Live => {
                if current.capture.update_title(&title) {
                    self.title = title;
                }
            }
            InputState::AfterCtrlC { deferred_title: _ } => {
                current.input = InputState::AfterCtrlC {
                    deferred_title: Some(title),
                }
            }
        }
    }
    fn require(&mut self, id: &str) -> Result<&mut RegisteredCapture> {
        self.current
            .as_mut()
            .filter(|current| current.id == id)
            .with_context(|| format!("terminal marker references unknown command {id}"))
    }
}
