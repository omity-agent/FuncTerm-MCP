use alloc::sync::Arc;
mod routes;
mod schema;
mod script;
use super::arguments::{ManualWriteInput, NewTabOptions, RunInput, ViewQuery};
use crate::foundation::config::Settings;
use crate::runtime::protocol::{EnvironmentSnapshot, Request};
use anyhow::Result;
use core::time::Duration;
pub(super) use routes::router;
use std::sync::LazyLock;
pub(super) struct BatchContext {
    load_profile: bool,
    separate_output: bool,
    environment: LazyLock<Arc<EnvironmentSnapshot>>,
}
impl BatchContext {
    pub(super) const fn new(settings: &Settings) -> Self {
        Self {
            load_profile: settings.shell.load_profile,
            separate_output: settings.output.separate,
            environment: LazyLock::new(|| Arc::new(EnvironmentSnapshot::capture())),
        }
    }
}
pub(super) trait Operation {
    const LIST_PARAMETER: &'static str;
    fn tab_id(&self) -> Option<&str> {
        None
    }
    fn prepare(self, context: &BatchContext) -> Result<impl FnOnce(Duration) -> Request + Send>;
}
impl Operation for NewTabOptions {
    const LIST_PARAMETER: &'static str = "tabs";
    fn prepare(self, context: &BatchContext) -> Result<impl FnOnce(Duration) -> Request + Send> {
        let request = Request::new_tab(
            Arc::clone(&context.environment),
            self.target_device.as_deref(),
            self.starting_directory.as_deref().map(std::path::Path::new),
            self.starting_shell.as_deref(),
            context.load_profile,
            self.elevated,
        )?;
        Ok(move |_| request)
    }
}
impl Operation for ManualWriteInput {
    const LIST_PARAMETER: &'static str = "inputs";
    fn tab_id(&self) -> Option<&str> {
        Some(&self.tab_id)
    }
    fn prepare(self, _context: &BatchContext) -> Result<impl FnOnce(Duration) -> Request + Send> {
        let (tab_id, input) = self.into_parts()?;
        Ok(move |wait_timeout| Request::ManualWrite {
            tab_id,
            input,
            wait_timeout,
        })
    }
}
impl Operation for RunInput {
    const LIST_PARAMETER: &'static str = "commands";
    fn tab_id(&self) -> Option<&str> {
        Some(&self.tab_id)
    }
    fn prepare(self, context: &BatchContext) -> Result<impl FnOnce(Duration) -> Request + Send> {
        Ok(move |wait_timeout| Request::Run {
            tab_id: self.tab_id,
            command: self.command,
            separate_output: self.separate_output.unwrap_or(context.separate_output),
            wait_timeout,
        })
    }
}
impl Operation for ViewQuery {
    const LIST_PARAMETER: &'static str = "queries";
    fn prepare(self, _context: &BatchContext) -> Result<impl FnOnce(Duration) -> Request + Send> {
        Ok(move |wait_timeout| Request::View {
            id: self.id,
            wait_timeout,
            start_token: self.start_token,
        })
    }
}
