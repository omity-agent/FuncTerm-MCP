use super::executable::is_functerm_shim_directory;
use std::ffi::OsString;
use std::process::Command;
use std::sync::LazyLock;
static INHERITED_PATH: LazyLock<Option<OsString>> = LazyLock::new(|| {
    let path = std::env::var_os("PATH")?;
    let entries = std::env::split_paths(&path).filter(|entry| !is_functerm_shim_directory(entry));
    Some(std::env::join_paths(entries).unwrap())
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
