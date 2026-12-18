mod routes;
mod schema;
mod script;
use super::arguments::{ManualWriteInput, NewTabOptions, RunInput, ViewQuery};
use crate::foundation::config::Settings;
use crate::runtime::protocol::Request;
use anyhow::Result;
use core::time::Duration;
pub(super) use routes::router;
pub(super) trait Operation {
    const LIST_PARAMETER: &'static str;
    fn tab_id(&self) -> Option<&str> {
        None
    }
    fn prepare(self, settings: &Settings) -> Result<impl FnOnce(Duration) -> Request + Send>;
}
impl Operation for NewTabOptions {
    const LIST_PARAMETER: &'static str = "tabs";
    fn prepare(self, settings: &Settings) -> Result<impl FnOnce(Duration) -> Request + Send> {
        let request = Request::new_tab(
            self.starting_directory.as_deref().map(std::path::Path::new),
            self.starting_shell,
            settings.shell.load_profile,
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
    fn prepare(self, _settings: &Settings) -> Result<impl FnOnce(Duration) -> Request + Send> {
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
    fn prepare(self, settings: &Settings) -> Result<impl FnOnce(Duration) -> Request + Send> {
        Ok(move |wait_timeout| Request::Run {
            tab_id: self.tab_id,
            command: self.command,
            separate_output: self.separate_output.unwrap_or(settings.output.separate),
            wait_timeout,
        })
    }
}
impl Operation for ViewQuery {
    const LIST_PARAMETER: &'static str = "queries";
    fn prepare(self, _settings: &Settings) -> Result<impl FnOnce(Duration) -> Request + Send> {
        Ok(move |wait_timeout| Request::View {
            id: self.id,
            wait_timeout,
            start_token: self.start_token,
        })
    }
}
