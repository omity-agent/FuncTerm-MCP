use super::{CaptureEnd, CommandCapture, ShellPrompt, Terminal};
use crate::runtime::wait_until;
use alloc::sync::Arc;
use anyhow::{Context as _, Result, bail};
use core::time::Duration;
use std::time::Instant;
impl Terminal {
    pub(crate) fn capture_command<T>(
        &self,
        command_id: &str,
        fences: super::CommandFences,
        frame_id: u32,
        separate_output: bool,
        submit: impl FnOnce(Arc<CommandCapture>) -> Result<T>,
    ) -> Result<T> {
        let mut state = self.state.lock();
        if let Some(message) = state.reader_failure.as_deref() {
            bail!("cannot start command after terminal reader failure: {message}");
        }
        if state.reader_closed {
            bail!("cannot start command after terminal reader closed");
        }
        let screen = Arc::clone(&state.screen);
        state.captures.register(
            command_id,
            fences,
            frame_id,
            separate_output,
            screen,
            submit,
        )
    }
    pub(crate) fn complete_at_prompt(&self, id: &str, capture: &CommandCapture) -> Result<()> {
        let mut state = self.state.lock();
        if matches!(capture.input_window()?, super::InputWindow::Finished) {
            return Ok(());
        }
        state.captures.finish(id, CaptureEnd::Prompt)
    }
    pub(crate) async fn wait_for_prompt_after(&self, after: Instant) -> Result<Arc<ShellPrompt>> {
        let mut observed = None;
        wait_until(&self.changed, Duration::MAX, || {
            observed = self
                .state
                .lock()
                .prompt
                .as_ref()
                .filter(|prompt| prompt.observed_at > after)
                .cloned();
            Ok(observed.is_some())
        })
        .await?;
        observed.context("terminal did not report a fresh prompt")
    }
    pub(crate) fn prepare_input<T>(
        &self,
        id: &str,
        capture: &CommandCapture,
        interrupt: bool,
        target: impl FnOnce(super::InputWindow) -> Result<T>,
    ) -> Result<(u64, T)> {
        let mut state = self.state.lock();
        if let Some(message) = state.reader_failure.as_deref() {
            bail!("terminal reader is unavailable: {message}");
        }
        if state.reader_closed {
            bail!("terminal reader is closed");
        }
        let window = capture.input_window()?;
        let route = target(window)?;
        if interrupt && matches!(window, super::InputWindow::Active) {
            state.captures.request_interrupt(id);
        }
        Ok((state.visible_revision, route))
    }
    pub(crate) async fn wait_for_visible_change(
        &self,
        visible_revision: u64,
        wait_timeout: Duration,
    ) -> Result<()> {
        if wait_timeout.is_zero() {
            return Ok(());
        }
        wait_until(&self.changed, wait_timeout, || {
            let state = self.state.lock();
            if let Some(message) = state.reader_failure.as_deref() {
                bail!("terminal reader failed while waiting for output: {message}");
            }
            Ok(state.visible_revision != visible_revision
                || state.reader_closed
                || state.process_exited)
        })
        .await?;
        Ok(())
    }
    pub(crate) fn closed_during_startup(&self) -> Result<bool> {
        let state = self.state.lock();
        if let Some(message) = state.process_failure.as_deref() {
            bail!("{message}");
        }
        if let Some(message) = state.reader_failure.as_deref() {
            bail!("terminal reader is unavailable: {message}");
        }
        Ok(state.reader_closed || state.process_exited)
    }
    pub(crate) fn process_exited(&self) {
        self.state.lock().process_exited = true;
        self.lifetime_changed.notify(usize::MAX);
        self.changed.notify(usize::MAX);
    }
    pub(crate) fn process_failed(&self, message: String) {
        self.state.lock().process_failure = Some(message);
        self.lifetime_changed.notify(usize::MAX);
    }
    pub(crate) async fn wait_for_exit(&self) -> Result<bool> {
        wait_until(&self.lifetime_changed, Duration::MAX, || {
            let state = self.state.lock();
            if state.session_stopped {
                return Ok(true);
            }
            if let Some(message) = state.process_failure.as_deref() {
                bail!("{message}");
            }
            Ok(state.process_exited)
        })
        .await?;
        Ok(!self.state.lock().session_stopped)
    }
    pub(crate) fn session_stopped(&self) {
        self.state.lock().session_stopped = true;
        self.lifetime_changed.notify(usize::MAX);
        self.changed.notify(usize::MAX);
    }
    pub(crate) async fn wait_for_shutdown(&self) -> Result<()> {
        wait_until(&self.lifetime_changed, Duration::MAX, || {
            Ok(self.state.lock().session_stopped)
        })
        .await?;
        Ok(())
    }
    pub(crate) fn reader_closed(&self) {
        let mut state = self.state.lock();
        if let Err(error) = state.captures.freeze() {
            let message = format!("failed to finish closed terminal capture: {error:#}");
            state.captures.fail(&message);
            state.reader_failure = Some(message);
        }
        state.reader_closed = true;
        drop(state);
        self.changed.notify(usize::MAX);
    }
    pub(crate) fn reader_failed(&self, message: &str) {
        let mut state = self.state.lock();
        state.captures.fail(message);
        state.reader_closed = true;
        state.reader_failure = Some(message.to_owned());
        drop(state);
        self.changed.notify(usize::MAX);
    }
}
