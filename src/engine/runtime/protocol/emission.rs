use super::RichText;
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) enum CommandOutput {
    Separated { stdout: RichText, stderr: RichText },
    Terminal { output: RichText },
}
#[derive(Debug, Serialize, rmcp::schemars::JsonSchema)]
#[serde(untagged)]
pub(crate) enum OutputPresentation<'view> {
    Separated {
        stdout: &'view str,
        stderr: &'view str,
    },
    Terminal {
        output: &'view str,
    },
}
impl CommandOutput {
    #[expect(
        clippy::pattern_type_mismatch,
        reason = "borrow output buffers without cloning or ref bindings"
    )]
    pub(crate) const fn is_empty(&self) -> bool {
        match self {
            Self::Separated { stdout, stderr } => stdout.text.is_empty() && stderr.text.is_empty(),
            Self::Terminal { output } => output.text.is_empty(),
        }
    }
    #[expect(
        clippy::pattern_type_mismatch,
        reason = "borrow output buffers without cloning or ref bindings"
    )]
    pub(crate) fn presentation(&self) -> OutputPresentation<'_> {
        match self {
            Self::Separated { stdout, stderr } => OutputPresentation::Separated {
                stdout: &stdout.text,
                stderr: &stderr.text,
            },
            Self::Terminal { output } => OutputPresentation::Terminal {
                output: &output.text,
            },
        }
    }
}
