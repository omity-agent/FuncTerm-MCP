use super::interface::Args;
use crate::foundation::config;
use alloc::collections::BTreeMap;
use anyhow::{Context as _, Result, ensure};
use clap::{Command, CommandFactory as _, FromArgMatches as _, Parser as _, error::ErrorKind};
use serde::Deserialize;
#[derive(Deserialize)]
struct HelpSettings {
    cli: CommandHelp,
}
#[derive(Deserialize)]
struct CommandHelp {
    description: String,
    #[serde(default)]
    parameters: BTreeMap<String, String>,
    #[serde(default)]
    commands: BTreeMap<String, Self>,
}
impl CommandHelp {
    fn apply(mut self, mut command: Command) -> Result<Command> {
        for child in command
            .get_subcommands_mut()
            .filter(|child| !child.is_hide_set())
        {
            let help = self
                .commands
                .remove(child.get_name())
                .with_context(|| format!("missing CLI description for {}", child.get_name()))?;
            *child = help.apply(core::mem::take(child))?;
        }
        let configured = command.about(self.description).mut_args(|argument| {
            if let Some(help) = self.parameters.remove(argument.get_id().as_str()) {
                argument.help(help)
            } else {
                argument
            }
        });
        for argument in configured.get_arguments() {
            ensure!(
                argument.get_help().is_some(),
                "missing CLI description for {}.{}",
                configured.get_name(),
                argument.get_id()
            );
        }
        ensure!(
            self.commands.is_empty() && self.parameters.is_empty(),
            "unknown CLI help entries for {}: {:?} {:?}",
            configured.get_name(),
            self.commands.keys(),
            self.parameters.keys()
        );
        Ok(configured)
    }
}
pub(super) fn parse() -> Result<Args> {
    match Args::try_parse() {
        Ok(args) => Ok(args),
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::DisplayHelp | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
            ) =>
        {
            let help = config::embedded::<HelpSettings>()?;
            let command = help.cli.apply(Args::command())?;
            Ok(Args::from_arg_matches_mut(&mut command.get_matches())?)
        }
        Err(error) => error.exit(),
    }
}
