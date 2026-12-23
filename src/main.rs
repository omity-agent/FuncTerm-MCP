use anyhow::Result;
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;
fn main() -> Result<std::process::ExitCode> {
    functerm::run()
}
