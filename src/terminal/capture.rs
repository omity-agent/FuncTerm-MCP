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
    interruption: Interruption,
}
#[derive(Clone)]
enum Interruption {
    None,
    Requested,
    Prompt(String),
}
#[derive(Clone)]
enum CapturePhase {
    Pending,
    Active(Instant),
    Finished(Option<Duration>),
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
                interruption: Interruption::None,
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
            CapturePhase::Active(_) if !matches!(state.interruption, Interruption::Prompt(_)) => {
                Ok(InputWindow::Active)
            }
            CapturePhase::Finished(_) => Ok(InputWindow::Finished),
            CapturePhase::Pending | CapturePhase::Active(_) => Ok(InputWindow::Closed),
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
            let state = self.state.lock();
            let boundary = (state.phase.clone(), state.interruption.clone());
            drop(state);
            match boundary {
                (CapturePhase::Failed(message), _) => bail!("{message}"),
                (CapturePhase::Finished(_), _) => Ok(true),
                (CapturePhase::Active(_), Interruption::Prompt(cwd)) => {
                    prompt = Some(cwd);
                    Ok(true)
                }
                (CapturePhase::Pending | CapturePhase::Active(_), _) => Ok(false),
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
                CapturePhase::Active(_) | CapturePhase::Finished(_) => Ok(true),
                CapturePhase::Failed(message) => bail!("{message}"),
            }
        })
        .await
    }
    pub(crate) fn cancel(&self) -> Result<String> {
        let mut state = self.state.lock();
        if let Some(output) = state.output.as_mut() {
            output.finish()?;
        }
        state.phase = CapturePhase::Finished(state.phase.elapsed());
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
    pub(super) fn request_interrupt(&self) -> bool {
        let mut state = self.state.lock();
        if !matches!(state.phase, CapturePhase::Active(_)) {
            return false;
        }
        state.interruption = Interruption::Requested;
        true
    }
    pub(crate) fn interrupted(&self) -> bool {
        !matches!(self.state.lock().interruption, Interruption::None)
    }
    pub(super) fn observe_prompt(&self, cwd: &str) {
        let mut state = self.state.lock();
        if matches!(state.phase, CapturePhase::Active(_))
            && matches!(state.interruption, Interruption::Requested)
        {
            state.interruption = Interruption::Prompt(cwd.to_owned());
            drop(state);
            self.changed.notify(usize::MAX);
        }
    }
    pub(super) fn fail(&self, message: &str) {
        let mut state = self.state.lock();
        if !matches!(state.phase, CapturePhase::Finished(_)) {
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
            Self::Finished(elapsed) => elapsed,
            Self::Pending | Self::Failed(_) => None,
        }
    }
}
