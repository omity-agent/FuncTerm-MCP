use super::super::{
    pty::ShellSession,
    tab::{Tab, TabOperation},
};
use super::records::{CommandRecord, create_record, discard_record};
use super::{ManagedCommand, SessionEnd};
use crate::foundation::{contract, filesystem::path_text};
use crate::runtime::bridge::Receipt;
use crate::runtime::protocol::{KeyboardInput, RequestRejected, ViewResult};
use crate::shell::{ShellChoice, frame::ShellRoute};
use alloc::sync::Arc;
use anyhow::Result;
use core::time::Duration;
use scopeguard::{ScopeGuard, guard};
impl TabOperation {
    fn abort(&mut self, session: &ShellSession) {
        if let Err(cleanup) =
            self.end_session(session, SessionEnd::Failed(super::RuntimeFailure::Input))
        {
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
        let hub = &session.control.hub;
        let route = hub.dispatch_route(self.id())?;
        let choice = route.frame.choice;
        if separate_output && !choice.supports_separated_output() {
            return Err(RequestRejected::new(
                "NuShell does not support separate_output=true; use separate_output=false",
            )
            .into());
        }
        let record = guard(
            Arc::new(create_record(&session.command_root, command_id)?),
            |record| discard_record(&record),
        );
        let wakeup = choice.dispatch_wakeup(&record.directory)?;
        let receipt = record.prepare(
            &route,
            command_text,
            separate_output,
            session.screen.title(),
        )?;
        let managed = session.screen.capture_command(
            &record.id,
            record.fences.clone(),
            route.frame.id(),
            (!separate_output).then(|| Arc::clone(&self.store)),
            |capture| {
                let command = Arc::new(ManagedCommand::new(
                    route.frame,
                    Arc::clone(&record),
                    capture,
                    Arc::clone(&self.store),
                    session.command_start_timeout,
                ));
                hub.submit(&route, Arc::clone(&command), receipt)?;
                Ok(command)
            },
        )?;
        drop(ScopeGuard::into_inner(record));
        if let Some(line) = wakeup {
            session
                .write_invocation(&line)
                .inspect_err(|_| self.abort(&session))?;
        }
        self.supervise(session.terminal(), session.hub(), Arc::clone(&managed));
        Ok(managed)
    }
}
impl CommandRecord {
    fn prepare(
        &self,
        route: &ShellRoute,
        command: String,
        separate_output: bool,
        title: String,
    ) -> Result<Receipt> {
        let choice = route.frame.choice;
        let command_source = choice.command_source(command);
        let source = if choice == ShellChoice::Cmd {
            fs_err::write(
                self.directory.join(contract::COMMAND_SCRIPT_FILE),
                command_source,
            )?;
            String::new()
        } else {
            command_source
        };
        #[cfg(windows)]
        contract::validate_window_title(&title)?;
        Ok(Receipt {
            command_id: self.id.clone(),
            directory: path_text(&self.directory, "command directory")?,
            working_directory: path_text(&route.cwd, "working directory")?,
            separate_output,
            source,
            #[cfg(windows)]
            title,
            #[cfg(windows)]
            start: self.fences.start(&self.id),
            #[cfg(unix)]
            start: format!(
                "{}{}",
                contract::window_title_sequence(&title)?,
                self.fences.start(&self.id)
            ),
        })
    }
}
impl Tab {
    pub(in crate::session) async fn manual_write(
        self: &Arc<Self>,
        input: KeyboardInput,
        wait_timeout: Duration,
    ) -> Result<ViewResult> {
        let busy = self
            .observe_session(|session| session.control.hub.busy_command())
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
