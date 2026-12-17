use super::ShellIdentity;
#[cfg(unix)]
use anyhow::Context as _;
use anyhow::{Result, ensure};
use base64_turbo::STANDARD;
use serde::{Deserialize, Serialize};
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::Path;
use wezterm_escape_parser::apc::KittyImageData;
pub(crate) const LIMIT: usize = 48 * 1024 * 1024;
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Hash, Eq, PartialEq)]
pub(crate) enum Medium {
    File,
    Temporary,
    Shared,
}
#[derive(Clone, Debug, Serialize, Deserialize, Hash, Eq, PartialEq)]
pub(crate) struct Resource {
    pub(crate) medium: Medium,
    pub(crate) name: String,
    pub(crate) offset: Option<u32>,
    pub(crate) size: Option<u32>,
}
impl Resource {
    fn read(&self) -> Result<Vec<u8>> {
        let limit = u32::try_from(LIMIT)?;
        ensure!(
            self.size.is_none_or(|n| n <= limit),
            "Kitty transmission too large"
        );
        if self.medium == Medium::Shared {
            let data = KittyImageData::SharedMem {
                name: self.name.clone(),
                data_offset: self.offset,
                data_size: self.size,
            }
            .load_data()?;
            ensure!(data.len() <= LIMIT, "shared image too large");
            return Ok(data);
        }
        let path = Path::new(&self.name);
        let mut file = std::fs::File::open(path)?;
        ensure!(
            file.metadata()?.is_file(),
            "Kitty image is not a regular file"
        );
        if let Some(offset) = self.offset {
            file.seek(SeekFrom::Start(u64::from(offset)))?;
        }
        let mut bytes = Vec::new();
        let length = self.size.unwrap_or(limit + 1);
        file.take(u64::from(length)).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= LIMIT, "Kitty image file too large");
        ensure!(
            self.size
                .is_none_or(|n| u32::try_from(bytes.len()) == Ok(n)),
            "incomplete Kitty image file"
        );
        if self.medium == Medium::Temporary && disposable(path)? {
            std::fs::remove_file(path)?;
        }
        Ok(bytes)
    }
    fn argument(&self) -> Result<String> {
        Ok(STANDARD.encode(rmp_serde::to_vec(self)?))
    }
}
fn disposable(path: &Path) -> Result<bool> {
    let resolved = std::fs::canonicalize(path)?;
    if !resolved.to_string_lossy().contains("tty-graphics-protocol") {
        return Ok(false);
    }
    #[cfg(unix)]
    if ["/tmp", "/var/tmp", "/dev/shm"]
        .iter()
        .any(|root| resolved.starts_with(root))
    {
        return Ok(true);
    }
    Ok(resolved.starts_with(std::fs::canonicalize(std::env::temp_dir())?))
}
pub(crate) fn serve(request: &str) -> Result<()> {
    #[cfg(windows)]
    {
        use super::access_token::{current_token, is_elevated};
        ensure!(
            !is_elevated(&current_token()?)?,
            "expected ordinary graphic reader"
        );
    }
    let resource: Resource = rmp_serde::from_slice(&STANDARD.decode(request)?)?;
    std::io::stdout().lock().write_all(&resource.read()?)?;
    Ok(())
}
impl ShellIdentity {
    pub(crate) fn load_graphic(&self, resource: &Resource) -> Result<Vec<u8>> {
        #[cfg(windows)]
        let output = {
            use windows_spawn::{Command, ConsoleMode, ParentProcess, SpawnOptions, Stdio};
            if !self.needs_normal_host() {
                return resource.read();
            }
            let parent = ParentProcess::from_handle(super::access_token::normal_parent()?)?;
            let options = SpawnOptions::new().parent_process(&parent);
            Command::new(std::env::current_exe()?)
                .console(ConsoleMode::NoWindow)
                .own_process_tree()
                .arg("internal-read-graphic")
                .arg(resource.argument()?)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output_with(options)?
        };
        #[cfg(unix)]
        let output = {
            if self.helper_arguments().is_none() {
                return resource.read();
            }
            let argv = self.command_line([
                std::env::current_exe()?.into_os_string(),
                "internal-read-graphic".into(),
                resource.argument()?.into(),
            ])?;
            let (program, args) = argv.split_first().context("missing graphic reader")?;
            std::process::Command::new(program).args(args).output()?
        };
        ensure!(
            output.status.success(),
            "graphic reader failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(output.stdout)
    }
}
