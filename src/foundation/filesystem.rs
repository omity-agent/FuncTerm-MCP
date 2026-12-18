use anyhow::{Context as _, Result};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
#[cfg(windows)]
pub(crate) fn copy_once(source: &Path, destination: &Path) -> Result<()> {
    if destination.try_exists()? {
        return Ok(());
    }
    publish_once(destination, |temporary| {
        fs_err::copy(source, temporary.path()).map(|_| ())
    })
}
pub(crate) fn write_replace(destination: &Path, contents: impl AsRef<[u8]>) -> Result<()> {
    let mut temporary = temporary_sibling(destination)?;
    temporary.write_all(contents.as_ref())?;
    temporary.persist(destination).with_context(|| {
        format!(
            "failed to atomically replace file {}",
            destination.display()
        )
    })?;
    Ok(())
}
#[cfg(windows)]
fn publish_once(
    destination: &Path,
    operation: impl FnOnce(&mut NamedTempFile) -> std::io::Result<()>,
) -> Result<()> {
    let mut temporary = temporary_sibling(destination)?;
    operation(&mut temporary)?;
    match temporary.persist_noclobber(destination) {
        Ok(_file) => Ok(()),
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
            error
                .file
                .close()
                .context("failed to remove unpublished temporary file")?;
            Ok(())
        }
        Err(error) => Err(error).with_context(|| {
            format!(
                "failed to atomically publish file {}",
                destination.display()
            )
        }),
    }
}
fn temporary_sibling(destination: &Path) -> Result<NamedTempFile> {
    let parent = destination
        .parent()
        .context("published file has no parent")?;
    fs_err::create_dir_all(parent)?;
    let temporary =
        NamedTempFile::new_in(parent).context("failed to create atomic publication file")?;
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    super::workspace_acl::inherit_publication_acl(temporary.path())?;
    Ok(temporary)
}
pub(crate) fn path_text(path: &Path, role: &str) -> Result<String> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| anyhow::anyhow!("{role} is not valid UTF-8: {}", path.display()))
}
use super::{RequestRejected, environment::EnvironmentSnapshot};
use regex::Regex;
use std::sync::LazyLock;
impl EnvironmentSnapshot {
    pub(crate) fn starting_directory(&self, input: Option<&Path>) -> Result<PathBuf> {
        let path = match input {
            Some(path) => match path.to_str() {
                Some(text) => PathBuf::from(self.expand_path(text)?),
                None => path.to_path_buf(),
            },
            None => PathBuf::new(),
        };
        if path.is_absolute() {
            return Ok(path);
        }
        let base = std::env::current_dir().context("failed to locate program working directory")?;
        Ok(if input.is_some() {
            base.join(path)
        } else {
            base
        })
    }
    fn expand_path(&self, input: &str) -> Result<String> {
        static VARIABLES: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(concat!(
                r"%([^%/\\\x00=]+)%|",
                r"\$\{([^}/\\\x00=]+)\}|",
                r"\$((?i:env:)?[A-Za-z_][A-Za-z0-9_]*)"
            ))
            .unwrap()
        });
        let reject = |name: &str| {
            RequestRejected::new(format!(
                "invalid starting_directory {input:?}: {name} is undefined, empty or not valid UTF-8"
            ))
        };
        let mut output = String::with_capacity(input.len());
        let home = || {
            std::env::home_dir()
                .and_then(|path| path.into_os_string().into_string().ok())
                .ok_or_else(|| reject("home directory"))
        };
        let rest = if let Some(suffix) = input.strip_prefix('~')
            && (suffix.is_empty() || suffix.starts_with(['/', '\\']))
        {
            output.push_str(&home()?);
            suffix
        } else {
            input
        };
        let mut offset = 0;
        for captures in VARIABLES.captures_iter(rest) {
            let token = captures.get(0).unwrap();
            output.push_str(rest.get(offset..token.start()).unwrap());
            let (_, [raw]) = captures.extract();
            let name = match raw.split_once(':') {
                Some((prefix, key))
                    if prefix.eq_ignore_ascii_case("env") && token.as_str().starts_with('$') =>
                {
                    key
                }
                _ => raw,
            };
            if let Some(value) = self.value(name) {
                let text = value
                    .to_str()
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| reject(name))?;
                output.push_str(text);
            } else if raw == "HOME" && token.as_str().starts_with('$') {
                output.push_str(&home()?);
            } else {
                return Err(reject(name).into());
            }
            offset = token.end();
        }
        output.push_str(rest.get(offset..).unwrap());
        Ok(output)
    }
}
