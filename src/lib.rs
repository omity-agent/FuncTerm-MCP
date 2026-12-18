#![cfg_attr(unix, feature(process_setsid))]
#![feature(once_cell_try)]
mod app;
mod foundation;
mod mcp;
mod runtime;
mod session;
pub mod shell;
mod shim;
mod terminal;
extern crate alloc;
use anyhow::Result;
#[inline]
pub async fn run() -> Result<std::process::ExitCode> {
    if let Some(code) = shim::run_if_requested()? {
        return Ok(shim::process_exit(code));
    }
    app::run().await
}
fn init_diagnostics(filter: &str) -> anyhow::Result<()> {
    use anyhow::Context as _;
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_new(filter).context("invalid diagnostics_filter")?,
        )
        .with_writer(std::io::stderr)
        .try_init()
        .map_err(|error| anyhow::anyhow!("failed to initialize diagnostics: {error}"))
}
