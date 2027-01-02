pub(crate) mod console;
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
    Daemon(DaemonRequest),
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
#[derive(Clone, Copy, Serialize, Deserialize)]
pub(crate) struct Restart {
    pub(crate) offline: bool,
    pub(crate) single_parameter_run: bool,
}
#[derive(Serialize, Deserialize)]
pub(crate) struct DaemonRequest {
    pub(crate) service_name: String,
    pub(crate) command: Option<String>,
    pub(crate) force: bool,
    pub(crate) restart: Option<Restart>,
}
#[derive(Serialize, Deserialize)]
pub(crate) enum DaemonReply {
    InactiveCommand,
    OtherService,
    ForceRequired,
    Accepted,
    Busy,
}
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Reply {
    pub(crate) boundary: String,
    pub(crate) receipt: Option<Receipt>,
}
pub(crate) fn exchange(request: &Request) -> Result<Reply> {
    query(request)
}
pub(crate) fn query<T>(request: &Request) -> Result<T>
where
    T: serde::de::DeserializeOwned,
{
    Channel::connect()?.request(request)
}
pub(crate) struct Channel(std::io::BufReader<LocalSocketStream>);
impl Channel {
    pub(crate) fn connect() -> Result<Self> {
        let endpoint = std::env::var(shims::CONTROL_ENV)?;
        let key = std::env::var(shims::KEY_ENV)?;
        let frame = ShellFrame::from_environment()?;
        let mut socket =
            LocalSocketStream::connect(endpoint.as_str().to_fs_name::<GenericFilePath>()?)?;
        writeln!(socket, "{key} {}", frame.id())?;
        Ok(Self(std::io::BufReader::new(socket)))
    }
    fn request<T>(&mut self, request: &Request) -> Result<T>
    where
        T: serde::de::DeserializeOwned,
    {
        writeln!(self.0.get_mut(), "{}", sonic_rs::to_string(request)?)?;
        let mut response = String::new();
        self.0.read_line(&mut response)?;
        sonic_rs::from_str(&response).context("shell control request failed")
    }
    #[cfg(windows)]
    pub(crate) fn boundary(&mut self, request: &Request) -> Result<()> {
        emit(false, &self.request::<Reply>(request)?.boundary)
    }
    pub(crate) fn claim(&mut self) -> Result<Receipt> {
        let receipt = self
            .request::<Reply>(&Request::Claim)?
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
        Ok(receipt)
    }
}
pub(crate) fn ready(stdio: bool) -> Result<()> {
    emit(stdio, &exchange(&Request::Ready)?.boundary)
}
pub(crate) fn claim_command() -> Result<String> {
    let shell = ShellFrame::from_environment()?.choice;
    let receipt = Channel::connect()?.claim()?;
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
        replay_streams(directory, stdio)?;
    }
    emit(stdio, &exchange(request)?.boundary)
}
pub(crate) fn replay_streams(directory: &Path, stdio: bool) -> Result<()> {
    let mut terminal = output(stdio)?;
    for name in [
        crate::foundation::contract::STDOUT_FILE,
        crate::foundation::contract::STDERR_FILE,
    ] {
        let mut stream = fs_err::File::open(directory.join(name))?;
        std::io::copy(&mut stream, &mut terminal)?;
    }
    terminal.flush()?;
    Ok(())
}
fn output(stdio: bool) -> Result<Box<dyn Write>> {
    if stdio {
        Ok(Box::new(std::io::stdout()))
    } else {
        Ok(Box::new(crate::runtime::bridge::console::terminal_output()?))
    }
}
pub(crate) fn emit(stdio: bool, text: &str) -> Result<()> {
    if !text.is_empty() {
        let mut terminal = output(stdio)?;
        terminal.write_all(text.as_bytes())?;
        terminal.flush()?;
    }
    Ok(())
}
pub(crate) fn active_command_id() -> Result<Option<String>> {
    let Some(value) = std::env::var_os(shims::COMMAND_ID_ENV) else {
        return Ok(None);
    };
    let command_id = value
        .into_string()
        .map_err(|_value| anyhow::anyhow!("command id is not UTF-8"))?;
    Ok(Some(command_id))
}
