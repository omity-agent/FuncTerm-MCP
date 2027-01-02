use anyhow::{Context as _, Result};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
#[cfg(windows)]
pub(crate) fn copy_once(source: &Path, destination: &Path) -> Result<()> {
    if destination.try_exists()? {
        return Ok(());
    }
    let temporary = temporary_sibling(destination)?;
    fs_err::copy(source, temporary.path())?;
    match temporary.persist_noclobber(destination) {
        Ok(_file) => Ok(()),
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => error
            .file
            .close()
            .context("failed to remove unpublished temporary file"),
        Err(error) => Err(error).with_context(|| {
            format!(
                "failed to atomically publish file {}",
                destination.display()
            )
        }),
    }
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
#[derive(Clone, Debug, serde::Deserialize, PartialEq, Eq, serde::Serialize)]
pub(crate) struct StartingDirectory {
    pub(crate) input: PathBuf,
    base: PathBuf,
    home: Option<PathBuf>,
}
impl StartingDirectory {
    pub(crate) fn capture(input: Option<&Path>) -> Result<Self> {
        let path = input.unwrap_or_else(|| Path::new(""));
        Ok(Self {
            input: path.to_owned(),
            base: std::env::current_dir().context("failed to locate program working directory")?,
            home: path
                .to_str()
                .filter(|text| text.starts_with('~') || text.contains('$'))
                .and_then(|_text| std::env::home_dir()),
        })
    }
    pub(crate) fn resolve(self, environment: &EnvironmentSnapshot) -> Result<PathBuf> {
        let path = match self.input.to_str() {
            Some("") => self.base,
            Some(text) => {
                self.base
                    .join(Self::expand_path(text, environment, self.home.as_deref())?)
            }
            None => self.base.join(self.input),
        };
        validate_directory(&path)?;
        Ok(path)
    }
    fn expand_path(
        input: &str,
        environment: &EnvironmentSnapshot,
        client_home: Option<&Path>,
    ) -> Result<String> {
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
            client_home
                .and_then(Path::to_str)
                .ok_or_else(|| reject("home directory"))
        };
        let rest = if let Some(suffix) = input.strip_prefix('~')
            && (suffix.is_empty() || suffix.starts_with(['/', '\\']))
        {
            output.push_str(home()?);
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
            if let Some(value) = environment.value(name) {
                let text = value
                    .to_str()
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| reject(name))?;
                output.push_str(text);
            } else if raw == "HOME" && token.as_str().starts_with('$') {
                output.push_str(home()?);
            } else {
                return Err(reject(name).into());
            }
            offset = token.end();
        }
        output.push_str(rest.get(offset..).unwrap());
        Ok(output)
    }
}
fn validate_directory(starting_directory: &Path) -> Result<()> {
    match starting_directory.metadata() {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => return Err(invalid_directory(starting_directory).into()),
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound
                    | std::io::ErrorKind::NotADirectory
                    | std::io::ErrorKind::InvalidInput
            ) =>
        {
            return Err(invalid_directory(starting_directory).into());
        }
        Err(error) => return Err(error).context("failed to inspect starting_directory"),
    }
    Ok(())
}
fn invalid_directory(path: &Path) -> RequestRejected {
    RequestRejected::new(format!(
        "starting_directory does not exist or is not a directory: {}",
        path.display()
    ))
}
