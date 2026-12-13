use anyhow::{Result, ensure};
use clap::ValueEnum;
use serde::Deserialize;
#[derive(Clone, Copy, Debug, ValueEnum, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum FixPrivilege {
    Normal,
    Elevated,
}
impl FixPrivilege {
    pub(crate) const fn elevated(self) -> bool {
        matches!(self, Self::Elevated)
    }
}
#[derive(Clone, Copy, Debug, ValueEnum, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum OutputMode {
    Separated,
    Terminal,
}
impl OutputMode {
    pub(crate) const fn separate_output(self) -> bool {
        matches!(self, Self::Separated)
    }
}
#[derive(Clone, Copy, Debug, Deserialize)]
pub(crate) struct ResourceAlertSettings {
    pub(crate) enabled: bool,
    pub(crate) cpu_percent: u8,
    pub(crate) ram_percent: u8,
    pub(crate) vram_percent: u8,
}
impl ResourceAlertSettings {
    pub(crate) fn apply_environment(&mut self) -> Result<()> {
        super::apply_parsed_override("FUNCTERM_RESOURCE_ALERTS", &mut self.enabled)?;
        for (name, threshold) in [
            ("FUNCTERM_RESOURCE_CPU_PERCENT", &mut self.cpu_percent),
            ("FUNCTERM_RESOURCE_RAM_PERCENT", &mut self.ram_percent),
            ("FUNCTERM_RESOURCE_VRAM_PERCENT", &mut self.vram_percent),
        ] {
            super::apply_parsed_override(name, threshold)?;
            ensure!(*threshold <= 100, "{name} must be an integer in 0..=100");
        }
        Ok(())
    }
}
