use crate::foundation::contract::EXECUTABLE_NAME;
use crate::shell::ShellChoice;
use anyhow::{Context as _, Result, ensure};
use parking_lot::Mutex;
use same_file::Handle;
use std::path::Path;
#[derive(Default)]
pub(crate) struct Installation {
    #[cfg(windows)]
    image: Mutex<Option<Handle>>,
    #[cfg(unix)]
    publishing: Mutex<()>,
}
fn aliases() -> impl Iterator<Item = &'static str> {
    ShellChoice::all()
        .iter()
        .flat_map(|choice| choice.shim_executable_names().iter().copied())
}
impl Installation {
    #[cfg(windows)]
    pub(crate) fn ensure(&self, directory: &Path) -> Result<()> {
        Self::reconcile(directory, &mut self.image.lock())
    }

    #[cfg(windows)]
    fn reconcile(directory: &Path, image: &mut Option<Handle>) -> Result<()> {
        fs_err::create_dir_all(directory)?;
        let entrypoint = directory.join(EXECUTABLE_NAME);
        let mut missing = Vec::new();
        let mut source = None;
        for name in core::iter::once(EXECUTABLE_NAME).chain(aliases()) {
            let path = directory.join(name);
            match Handle::from_path(&path) {
                Ok(handle) => {
                    if let Some(expected) = image.as_ref() {
                        ensure!(*expected == handle, "unexpected managed executable {name}");
                    } else {
                        ensure!(
                            name == EXECUTABLE_NAME,
                            "unrecognized managed executable {name}"
                        );
                        *image = Some(handle);
                    }
                    if source.is_none() {
                        source = Some(path);
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => missing.push(path),
                Err(error) => return Err(error).context("cannot inspect managed executable"),
            }
        }
        let origin = if let Some(existing) = source {
            existing
        } else {
            let executable =
                std::env::current_exe().context("failed to resolve current executable")?;
            crate::foundation::filesystem::copy_once(&executable, &entrypoint)?;
            *image = Some(Handle::from_path(&entrypoint)?);
            entrypoint
        };
        for path in missing {
            if path != origin {
                fs_err::hard_link(&origin, &path)?;
            }
        }
        Ok(())
    }
    #[cfg(unix)]
    pub(crate) fn ensure(&self, directory: &Path) -> Result<()> {
        let executable = std::env::current_exe().context("failed to resolve current executable")?;
        let expected = Handle::from_path(&executable)?;
        let _guard = self.publishing.lock();
        fs_err::create_dir_all(directory)?;
        for name in core::iter::once(EXECUTABLE_NAME).chain(aliases()) {
            let path = directory.join(name);
            match std::os::unix::fs::symlink(&executable, &path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    ensure!(
                        Handle::from_path(&path)? == expected,
                        "unexpected managed executable {name}"
                    );
                }
                Err(error) => return Err(error).context("cannot create managed executable"),
            }
        }
        Ok(())
    }
}
