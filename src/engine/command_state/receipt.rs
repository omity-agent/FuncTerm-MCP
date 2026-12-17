use crate::shell::ShellChoice;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
#[derive(Deserialize, Serialize)]
pub(crate) struct Receipt {
    pub(crate) command_id: String,
    pub(crate) directory: String,
    pub(crate) working_directory: String,
    pub(crate) separate_output: bool,
    pub(crate) source: String,
    #[cfg(windows)]
    pub(crate) title: String,
    pub(crate) start: String,
}
impl Receipt {
    pub(super) fn encode(&self, shell: ShellChoice) -> Result<String> {
        let separated = u8::from(self.separate_output);
        match shell {
            ShellChoice::Bash | ShellChoice::Zsh => Ok(format!(
                "{}\0{}\0{}\0{separated}\0{}\0{}\0",
                self.command_id, self.directory, self.working_directory, self.source, self.start
            )),
            ShellChoice::Cmd => {
                ensure!(
                    !self.directory.contains(['\r', '\n'])
                        && !self.working_directory.contains(['\r', '\n']),
                    "CMD command paths contain line breaks"
                );
                Ok(format!(
                    "{}\n{}\n{}\n{separated}",
                    self.command_id, self.directory, self.working_directory
                ))
            }
            ShellChoice::NuShell => Ok(sonic_rs::to_string(self)?),
            ShellChoice::PowerShell | ShellChoice::Bun | ShellChoice::Python => {
                anyhow::bail!("shell uses a persistent control stream")
            }
        }
    }
}
