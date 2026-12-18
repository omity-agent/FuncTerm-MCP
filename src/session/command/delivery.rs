use super::super::{
    pty::ShellSession,
    tab::{Tab, TabOperation},
};
use super::{ManagedCommand, SessionEnd};
use crate::runtime::protocol::{KeyboardInput, RequestRejected, ViewResult};
use crate::session::command::records::{create_record, discard_record};
use alloc::sync::Arc;
use anyhow::Result;
use core::time::Duration;
impl TabOperation {
    fn abort(&mut self, session: &ShellSession) {
        if let Err(cleanup) = self.end_session(session, SessionEnd::Failed) {
            tracing::error!("failed to close the Tab after input delivery failed");
            tracing::debug!(
                error = format!("{cleanup:#}"),
                "shell shutdown failure details"
            );
        }
    }
    pub(in crate::session) fn dispatch_command(
        &mut self,
        command_id: String,
        command_text: String,
        separate_output: bool,
    ) -> Result<Arc<ManagedCommand>> {
        let session = self.live_session()?;
        let frame = session.dispatch_frame(self.id())?;
        let choice = frame.choice;
        if separate_output && !choice.supports_separated_output() {
            return Err(RequestRejected::new(
                "NuShell does not support separate_output=true; use separate_output=false",
            )
            .into());
        }
        let record = create_record(
            &session.command_root,
            command_id,
            &session.control.hub.marker,
        )?;
        let capture = session
            .screen
            .capture_command(&record.id, frame.id(), separate_output)
            .inspect_err(|_error| discard_record(&record))?;
        let managed = Arc::new(ManagedCommand::new(
            frame,
            record,
            capture,
            Arc::clone(&self.tokenizer),
            session.command_start_timeout,
        ));
        session.reserve(Arc::clone(&managed));
        session
            .write_invocation(
                frame,
                command_text,
                Arc::clone(&managed.record),
                separate_output,
            )
            .inspect_err(|_| self.abort(&session))?;
        self.supervise(session.terminal(), session.hub(), Arc::clone(&managed));
        Ok(managed)
    }
}
impl Tab {
    pub(in crate::session) async fn manual_write(
        self: &Arc<Self>,
        input: KeyboardInput,
        wait_timeout: Duration,
    ) -> Result<ViewResult> {
        let busy = self
            .observe_session(ShellSession::busy_command)
            .ok_or_else(|| self.closed_tab())?;
        let expected = busy.ok_or_else(|| {
            RequestRejected::new(
                "manual_write is unavailable while the prompt is idle; use run for prompt commands",
            )
        })?;
        expected.wait_for_start().await?;
        let (terminal, revision) = self
            .with_operation(move |tab| {
                let target = tab.live_session()?;
                let revision = target
                    .write_keyboard_for_running_command(&expected, &input)
                    .inspect_err(|error| {
                        if !error.is::<RequestRejected>() {
                            tab.abort(&target);
                        }
                    })?;
                Ok((target.terminal(), revision))
            })
            .await?;
        terminal
            .wait_for_visible_change(revision, wait_timeout)
            .await?;
        self.with_operation(TabOperation::tab_view).await
    }
}
