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
use std::ffi::OsString;
use std::process::Command;
use std::sync::LazyLock;
static INHERITED_PATH: LazyLock<Option<OsString>> = LazyLock::new(|| {
    let path = std::env::var_os("PATH")?;
    let entries = std::env::split_paths(&path).filter(|entry| !is_functerm_shim_directory(entry));
    #[cfg(unix)]
    let test_path = {
        let portable = Path::new(env!("CARGO_MANIFEST_DIR")).join(".test-tools/powershell");
        entries.chain(portable.join("pwsh").is_file().then_some(portable))
    };
    #[cfg(not(unix))]
    let test_path = entries;
    Some(std::env::join_paths(test_path).unwrap())
});
pub(crate) fn apply(command: &mut Command, environment: &[(String, String)]) {
    for (name, _) in std::env::vars_os() {
        if name
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("FUNCTERM_")
        {
            command.env_remove(name);
        }
    }
    if let Some(path) = INHERITED_PATH.as_ref() {
        command.env("PATH", path);
    }
    command.envs(environment.iter().map(|pair| (&pair.0, &pair.1)));
}
