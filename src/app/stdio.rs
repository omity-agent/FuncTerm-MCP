use super::interface::RunModeOptions;
use crate::foundation::config::{self, FixPrivilege, OutputMode, WaitTimeoutMultiplier};
use anyhow::Result;
#[derive(Default, clap::Args)]
pub(super) struct Options {
    #[command(flatten)]
    run_mode: RunModeOptions,
    #[arg(long)]
    no_profile: bool,
    #[arg(long, value_enum)]
    fix_privilege: Option<FixPrivilege>,
    #[arg(long, value_enum)]
    output_mode: Option<OutputMode>,
    #[arg(long, allow_negative_numbers = true)]
    wait_timeout_min: Option<f64>,
    #[arg(long, allow_negative_numbers = true)]
    wait_timeout_max: Option<f64>,
    #[arg(long)]
    wait_timeout_multiplier: Option<WaitTimeoutMultiplier>,
}
impl Options {
    pub(super) async fn run(self) -> Result<()> {
        let mut settings = config::load()?;
        self.run_mode.apply(&mut settings);
        settings.shell.load_profile &= !self.no_profile;
        let timing = &mut settings.mcp.wait_timeout;
        if let Some(minimum) = self.wait_timeout_min {
            timing.minimum = minimum;
        }
        if let Some(maximum) = self.wait_timeout_max {
            timing.maximum = Some(maximum);
        }
        if let Some(multiplier) = self.wait_timeout_multiplier {
            timing.multiplier = multiplier;
        }
        timing.validate()?;
        crate::mcp::run(settings, self.fix_privilege, self.output_mode).await
    }
}
