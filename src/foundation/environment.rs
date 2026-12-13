use serde::{Deserialize, Serialize};
use std::ffi::{OsStr, OsString};
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) struct EnvironmentSnapshot {
    variables: Vec<(OsString, OsString)>,
}
impl EnvironmentSnapshot {
    pub(crate) fn capture() -> Self {
        Self::from_variables(std::env::vars_os().collect())
    }
    pub(crate) const fn from_variables(variables: Vec<(OsString, OsString)>) -> Self {
        Self { variables }
    }
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&OsStr, &OsStr)> {
        self.variables
            .iter()
            .map(|pair| (pair.0.as_os_str(), pair.1.as_os_str()))
    }
    pub(crate) fn into_variables(self) -> Vec<(OsString, OsString)> {
        self.variables
    }
    pub(crate) fn value(&self, expected_name: &str) -> Option<&OsStr> {
        self.iter()
            .find_map(|(name, value)| environment_name_equals(name, expected_name).then_some(value))
    }
}
pub(crate) fn environment_name_equals(actual: &OsStr, expected: &str) -> bool {
    if cfg!(windows) {
        actual.eq_ignore_ascii_case(expected)
    } else {
        actual == expected
    }
}
pub(crate) struct ShellStartup {
    pub(crate) args: Vec<String>,
    pub(crate) env: Vec<(OsString, OsString)>,
    pub(crate) ready_file: std::path::PathBuf,
}
