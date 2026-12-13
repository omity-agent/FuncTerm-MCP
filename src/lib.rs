#![cfg_attr(unix, feature(process_setsid))]
#![feature(once_cell_try)]
mod app;
mod engine;
mod foundation;
pub(crate) use engine::{mcp, runtime, shim};
pub mod shell;
extern crate alloc;
use anyhow::Result;
#[inline]
pub async fn run() -> Result<std::process::ExitCode> {
    if let Some(code) = shim::run_if_requested()? {
        return Ok(shim::process_exit(code));
    }
    app::cli::run().await
}
