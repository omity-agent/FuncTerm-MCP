use crate::runtime::protocol::{KeyboardInput, RequestRejected};
use crate::shell::ShellChoice;
use anyhow::{Result, bail};
use core::num::NonZeroUsize;
use serde::Deserialize;

fn starting_shell_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    let values = ShellChoice::all()
        .iter()
        .map(|choice| Some(choice.canonical_name()))
        .chain([Some(""), None])
        .collect::<Vec<_>>();
    schemars::json_schema!({"type": ["string", "null"], "enum": values})
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub(super) struct NewTabOptions {
    pub(super) target_device: Option<String>,
    pub(super) starting_directory: Option<String>,
    #[schemars(schema_with = "starting_shell_schema")]
    pub(super) starting_shell: Option<String>,
    #[serde(default)]
    pub(super) elevated: bool,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub(super) struct FixedNewTabOptions {
    pub(super) target_device: Option<String>,
    pub(super) starting_directory: Option<String>,
    #[schemars(schema_with = "starting_shell_schema")]
    pub(super) starting_shell: Option<String>,
}
impl FixedNewTabOptions {
    pub(super) fn with_privilege(self, elevated: bool) -> NewTabOptions {
        NewTabOptions {
            target_device: self.target_device,
            starting_directory: self.starting_directory,
            starting_shell: self.starting_shell,
            elevated,
        }
    }
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub(super) struct ManualWriteInput {
    pub(super) tab_id: String,
    #[serde(default)]
    pub(super) text: Option<String>,
    #[serde(default)]
    pub(super) bytes: Option<Vec<u8>>,
}
impl ManualWriteInput {
    pub(super) fn into_parts(self) -> Result<(String, KeyboardInput)> {
        let input = match (self.text, self.bytes) {
            (Some(input_text), None) => KeyboardInput::Text(input_text),
            (None, Some(input_bytes)) => KeyboardInput::Bytes(input_bytes),
            (Some(_), Some(_)) => bail!(RequestRejected::new(
                "text and bytes cannot be provided together",
            )),
            (None, None) => bail!(RequestRejected::new(
                "either text or bytes must be provided"
            )),
        };
        Ok((self.tab_id, input))
    }
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub(super) struct RunInput {
    pub(super) tab_id: String,
    pub(super) command: String,
    pub(super) separate_output: Option<bool>,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub(super) struct FixedCommandInput {
    pub(super) tab_id: String,
    pub(super) command: String,
}
impl FixedCommandInput {
    pub(super) fn with_output(self, separate_output: bool) -> RunInput {
        RunInput {
            tab_id: self.tab_id,
            command: self.command,
            separate_output: Some(separate_output),
        }
    }
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct NewTabRequest<T> {
    #[schemars(length(min = 1))]
    pub(super) tabs: Vec<T>,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct RunRequest<T> {
    #[schemars(length(min = 1))]
    pub(super) commands: Vec<T>,
    pub(super) wait_timeout: Option<f64>,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ScriptRequest {
    pub(super) script: String,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ManualWriteRequest {
    #[schemars(length(min = 1))]
    pub(super) inputs: Vec<ManualWriteInput>,
    pub(super) wait_timeout: Option<f64>,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ViewRequest {
    #[schemars(length(min = 1))]
    pub(super) queries: Vec<ViewQuery>,
    pub(super) wait_timeout: Option<f64>,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub(super) struct ViewQuery {
    pub(super) id: String,
    #[serde(default = "first_token")]
    pub(super) start_token: NonZeroUsize,
}
const fn first_token() -> NonZeroUsize {
    NonZeroUsize::MIN
}
