use anyhow::{Context as _, Result, ensure};
use core::str::FromStr;
use core::time::Duration;
use serde::Deserialize;
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(try_from = "f64")]
pub(crate) struct WaitTimeoutMultiplier(f64);
impl TryFrom<f64> for WaitTimeoutMultiplier {
    type Error = anyhow::Error;
    fn try_from(value: f64) -> Result<Self> {
        ensure!(
            value.is_finite() && value > 0.0_f64,
            "wait timeout multiplier must be finite and greater than zero"
        );
        Ok(Self(value))
    }
}
impl FromStr for WaitTimeoutMultiplier {
    type Err = anyhow::Error;
    fn from_str(value: &str) -> Result<Self> {
        Self::try_from(value.parse::<f64>()?)
    }
}
#[derive(Clone, Copy, Debug, Deserialize)]
pub(crate) struct WaitTimeoutSettings {
    #[serde(rename = "wait_timeout_default")]
    pub(crate) default_seconds: f64,
    #[serde(rename = "wait_timeout_min")]
    pub(crate) minimum: f64,
    #[serde(rename = "wait_timeout_max")]
    pub(crate) maximum: Option<f64>,
    #[serde(rename = "wait_timeout_multiplier")]
    pub(crate) multiplier: WaitTimeoutMultiplier,
}
impl WaitTimeoutSettings {
    pub(crate) fn validate(self) -> Result<()> {
        wait_timeout_from_seconds(self.minimum).context("invalid mcp.wait_timeout_min")?;
        if let Some(maximum) = self.maximum {
            wait_timeout_from_seconds(maximum).context("invalid mcp.wait_timeout_max")?;
            ensure!(
                maximum >= self.minimum,
                "mcp.wait_timeout_max must be greater than or equal to mcp.wait_timeout_min"
            );
        }
        wait_timeout_from_seconds(self.default_seconds)
            .context("invalid mcp.wait_timeout_default")?;
        self.scale(self.default_within_limits())
            .context("invalid effective mcp.wait_timeout_default")?;
        Ok(())
    }
    pub(crate) fn default_within_limits(self) -> f64 {
        let bounded = self.default_seconds.max(self.minimum);
        self.maximum.map_or(bounded, |maximum| bounded.min(maximum))
    }
    fn validate_input(self, seconds: f64) -> Result<()> {
        wait_timeout_from_seconds(seconds)?;
        ensure!(
            seconds >= self.minimum,
            "wait_timeout must be greater than or equal to {}",
            self.minimum
        );
        if let Some(maximum) = self.maximum {
            ensure!(
                seconds <= maximum,
                "wait_timeout must be less than or equal to {maximum}"
            );
        }
        Ok(())
    }
    fn scale(self, seconds: f64) -> Result<Duration> {
        wait_timeout_from_seconds(seconds * self.multiplier.0)
            .context("scaled wait timeout exceeds the supported duration range")
    }
    pub(crate) fn resolve(self, timeouts: impl IntoIterator<Item = f64>) -> Result<Duration> {
        let mut largest: Option<f64> = None;
        for seconds in timeouts {
            self.validate_input(seconds)?;
            largest = Some(largest.map_or(seconds, |current| current.max(seconds)));
        }
        self.scale(largest.unwrap_or_else(|| self.default_within_limits()))
    }
}
pub(crate) fn wait_timeout_from_seconds(seconds: f64) -> Result<Duration> {
    Duration::try_from_secs_f64(seconds)
        .context("wait timeout must be a finite non-negative number of seconds")
}
