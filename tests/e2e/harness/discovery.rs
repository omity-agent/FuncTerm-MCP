use std::path::{Path, PathBuf};
pub(crate) fn required(names: &[&str]) -> PathBuf {
    names
        .iter()
        .find_map(|name| {
            which::which_all(name)
                .ok()?
                .find(|path| !path.parent().is_some_and(is_functerm_shim_directory))
        })
        .unwrap_or_else(|| panic!("CI must install required executable: {}", names.join(", ")))
}
pub(crate) fn is_functerm_shim_directory(directory: &Path) -> bool {
    let suffix = std::env::consts::EXE_SUFFIX;
    let entrypoint = directory.join(format!("functerm{suffix}"));
    let bash = directory.join(format!("bash{suffix}"));
    same_file::is_same_file(entrypoint, bash).unwrap_or(false)
}
