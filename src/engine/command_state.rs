mod receipt;
#[cfg(windows)]
mod search_path;
use crate::shell::{ShellChoice, frame::ShellFrame, shims};
use anyhow::{Context as _, Result};
use interprocess::local_socket::{GenericFilePath, prelude::*};
pub(crate) use receipt::Receipt;
#[cfg(windows)]
pub(crate) use search_path::cmd_search_path;
use serde::{Deserialize, Serialize};
use std::io::{BufRead as _, Write};
use std::path::{Path, PathBuf};
#[derive(Serialize, Deserialize)]
#[serde(tag = "action")]
pub(crate) enum Request {
    Ready,
    Claim,
    Finish {
        id: String,
        code: i32,
        cwd: String,
        exit: bool,
        elapsed: Option<String>,
    },
    Enter {
        child: ShellFrame,
        cwd: PathBuf,
        command: Option<String>,
    },
    Leave {
        child: ShellFrame,
    },
}
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Reply {
    pub(crate) boundary: String,
    pub(crate) receipt: Option<Receipt>,
}
pub(crate) fn exchange(request: &Request) -> Result<Reply> {
    let endpoint = std::env::var(shims::CONTROL_ENV)?;
    let key = std::env::var(shims::KEY_ENV)?;
    let frame = ShellFrame::from_environment()?;
    let mut socket =
        LocalSocketStream::connect(endpoint.as_str().to_fs_name::<GenericFilePath>()?)?;
    let payload = sonic_rs::to_string(request)?;
    socket.write_all(format!("{key} {}\n{payload}\n", frame.id()).as_bytes())?;
    let mut response = String::new();
    std::io::BufReader::new(socket).read_line(&mut response)?;
    sonic_rs::from_str(&response).context("shell control request failed")
}
pub(crate) fn ready(stdio: bool) -> Result<()> {
    emit(stdio, &exchange(&Request::Ready)?.boundary)
}
pub(crate) fn claim_command() -> Result<String> {
    let shell = ShellFrame::from_environment()?.choice;
    let receipt = exchange(&Request::Claim)?
        .receipt
        .context("expected command receipt")?;
    #[cfg(windows)]
    {
        use windows::Win32::System::Console::SetConsoleTitleW;
        use windows::core::PCWSTR;
        let title = widestring::U16CString::from_str(&receipt.title)?;
        unsafe { SetConsoleTitleW(PCWSTR(title.as_ptr())) }
            .context("failed to restore console title")?;
    }
    if !matches!(shell, ShellChoice::Bash | ShellChoice::Zsh) {
        emit(false, &receipt.start)?;
    }
    receipt.encode(shell)
}
pub(crate) fn complete(
    request: &Request,
    directory: &Path,
    stdio: bool,
    replay: bool,
) -> Result<()> {
    if replay {
        let mut terminal = output(stdio)?;
        for name in [
            crate::foundation::contract::STDOUT_FILE,
            crate::foundation::contract::STDERR_FILE,
        ] {
            let mut stream = fs_err::File::open(directory.join(name))?;
            std::io::copy(&mut stream, &mut terminal)?;
        }
        terminal.flush()?;
    }
    emit(stdio, &exchange(request)?.boundary)
}
fn output(stdio: bool) -> Result<Box<dyn Write>> {
    if stdio {
        Ok(Box::new(std::io::stdout()))
    } else {
        Ok(Box::new(crate::engine::console::terminal_output()?))
    }
}
fn emit(stdio: bool, text: &str) -> Result<()> {
    if !text.is_empty() {
        let mut terminal = output(stdio)?;
        terminal.write_all(text.as_bytes())?;
        terminal.flush()?;
    }
    Ok(())
}
