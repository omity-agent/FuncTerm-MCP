use super::{rendering::CommandScreen, transcript::RenderedOutput};
use crate::runtime::protocol::RichText;
use crate::runtime::wait_until;
use alloc::sync::Arc;
use anyhow::{Result, bail, ensure};
use core::time::Duration;
use event_listener::Event;
use parking_lot::Mutex;
use std::time::Instant;
#[derive(Clone, Copy)]
pub(crate) enum InputWindow {
    Active,
    Finished,
    Closed,
}
pub(crate) struct CommandCapture {
    pub(crate) sources: super::Sources,
    state: Mutex<CaptureState>,
    changed: Event,
}
struct CaptureState {
    phase: CapturePhase,
    title: String,
    output: Option<RenderedOutput>,
}
#[derive(Clone)]
enum CapturePhase {
    Pending,
    Active(Instant),
    Finished(Option<Duration>, Option<String>),
    Failed(String),
}
impl CommandCapture {
    pub(super) fn new(
        initial: String,
        separate_output: bool,
        screen: Arc<Mutex<CommandScreen>>,
    ) -> Self {
        let sources = screen.lock().capture_sources(separate_output);
        Self {
            sources,
            state: Mutex::new(CaptureState {
                phase: CapturePhase::Pending,
                title: initial,
                output: (!separate_output).then(|| RenderedOutput::new(screen)),
            }),
            changed: Event::new(),
        }
    }
    pub(crate) fn title(&self) -> String {
        self.state.lock().title.clone()
    }
    pub(super) fn input_window(&self) -> Result<InputWindow> {
        let state = self.state.lock();
        match state.phase.clone() {
            CapturePhase::Active(_) => Ok(InputWindow::Active),
            CapturePhase::Finished(..) => Ok(InputWindow::Finished),
            CapturePhase::Pending => Ok(InputWindow::Closed),
            CapturePhase::Failed(message) => bail!("{message}"),
        }
    }
    pub(crate) fn elapsed(&self) -> Option<Duration> {
        self.state.lock().phase.elapsed()
    }
    pub(crate) fn output(&self) -> Result<Option<RichText>> {
        self.state
            .lock()
            .output
            .as_ref()
            .map(RenderedOutput::contents)
            .transpose()
    }
    pub(crate) async fn wait_for_boundary(&self) -> Result<Option<String>> {
        let mut prompt = None;
        wait_until(&self.changed, Duration::MAX, || {
            let phase = self.state.lock().phase.clone();
            match phase {
                CapturePhase::Failed(message) => bail!("{message}"),
                CapturePhase::Finished(_, cwd) => {
                    prompt = cwd;
                    Ok(true)
                }
                CapturePhase::Pending | CapturePhase::Active(_) => Ok(false),
            }
        })
        .await?;
        Ok(prompt)
    }
    pub(crate) async fn wait_started(&self, limit: Duration) -> Result<bool> {
        wait_until(&self.changed, limit, || {
            let phase = self.state.lock().phase.clone();
            match phase {
                CapturePhase::Pending => Ok(false),
                CapturePhase::Active(_) | CapturePhase::Finished(..) => Ok(true),
                CapturePhase::Failed(message) => bail!("{message}"),
            }
        })
        .await
    }
    pub(crate) fn finish(&self, prompt_cwd: Option<String>) -> Result<String> {
        let mut state = self.state.lock();
        if let Some(output) = state.output.as_mut() {
            output.finish()?;
        }
        state.phase = CapturePhase::Finished(state.phase.elapsed(), prompt_cwd);
        self.changed.notify(usize::MAX);
        Ok(state.title.clone())
    }
    pub(crate) fn freeze(&self) -> Result<()> {
        if let Some(output) = self.state.lock().output.as_mut() {
            output.finish()?;
        }
        Ok(())
    }
    pub(super) fn start(&self) -> Result<()> {
        let mut state = self.state.lock();
        ensure!(
            matches!(state.phase, CapturePhase::Pending),
            "terminal capture is not pending"
        );
        if let Some(output) = state.output.as_mut() {
            output.start()?;
        }
        state.phase = CapturePhase::Active(Instant::now());
        drop(state);
        self.changed.notify(usize::MAX);
        Ok(())
    }
    pub(super) fn update_title(&self, title: &str) -> bool {
        let mut state = self.state.lock();
        if !matches!(state.phase, CapturePhase::Active(_)) {
            return false;
        }
        title.clone_into(&mut state.title);
        true
    }
    pub(super) fn fail(&self, message: &str) {
        let mut state = self.state.lock();
        if !matches!(state.phase, CapturePhase::Finished(..)) {
            let failure = if let Some(output) = state.output.as_mut()
                && let Err(error) = output.finish()
            {
                format!("{message}; failed to freeze terminal output: {error:#}")
            } else {
                message.to_owned()
            };
            state.phase = CapturePhase::Failed(failure);
            self.changed.notify(usize::MAX);
        }
        drop(state);
    }
}
impl CapturePhase {
    fn elapsed(&self) -> Option<Duration> {
        match *self {
            Self::Active(started) => Some(started.elapsed()),
            Self::Finished(elapsed, _) => elapsed,
            Self::Pending | Self::Failed(_) => None,
        }
    }
}
