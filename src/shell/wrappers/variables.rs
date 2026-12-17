use crate::shell::shims::protected_environment_names;
use itertools::Itertools as _;
pub(in crate::shell) struct VariableNamespace(compact_str::CompactString);
impl VariableNamespace {
    pub(in crate::shell) fn new() -> Self {
        Self(crate::foundation::contract::random_suffix())
    }
    pub(in crate::shell) fn render(&self, template: &str) -> String {
        template.replace("@VAR_SUFFIX@", &self.0)
    }
}
pub(super) fn posix_environment_snapshot() -> String {
    crate::shell::shims::PROTECTED_ENVIRONMENT_NAMES
        .iter()
        .format_with("\n", |name, format| {
            format(&format_args!(
                "    protected_{name}_@VAR_SUFFIX@=\"${{{name}-}}\""
            ))
        })
        .to_string()
}
pub(super) fn posix_environment_restore() -> String {
    let protected = crate::shell::shims::PROTECTED_ENVIRONMENT_NAMES
        .iter()
        .format_with("\n", |name, format| {
            format(&format_args!(
                "    export {name}=\"$protected_{name}_@VAR_SUFFIX@\""
            ))
        });
    format!("{protected}\n    functerm_ensure_shim_path")
}
pub(super) fn nushell_protected_environment_names() -> String {
    protected_environment_names().join(" ")
}
pub(super) fn cmd_environment_restore() -> String {
    let cleared = protected_environment_names().format_with("\n", |name, format| {
        format(&format_args!("set \"{name}=\""))
    });
    format!(
        "{cleared}\nfor /f \"usebackq delims=\" %%e in (\"%~dp0protected_environment_file_@VAR_SUFFIX@.txt\") do set \"%%e\""
    )
}
pub(super) fn cmd_environment_capture() -> String {
    let patterns = protected_environment_names()
        .format_with(" ", |name, format| format(&format_args!("/c:\"{name}=\"")));
    format!(
        "findstr.exe /b /l {patterns} \"%~dp0environment_before_file_@VAR_SUFFIX@.txt\" > \"%~dp0protected_environment_file_@VAR_SUFFIX@.txt\""
    )
}
pub(super) fn powershell_protected_environment_names() -> String {
    protected_environment_names()
        .format_with(", ", |name, format| format(&format_args!("'{name}'")))
        .to_string()
}
pub(in crate::shell) fn quoted_protected_environment_names() -> String {
    protected_environment_names()
        .format_with(", ", |name, format| format(&format_args!("\"{name}\"")))
        .to_string()
}
use crate::foundation::environment::EnvironmentSnapshot;
use crate::shell::{ShellChoice, quote};
use anyhow::{Context as _, Result, bail, ensure};
pub(in crate::shell) fn startup_environment(
    shell: ShellChoice,
    environment: &EnvironmentSnapshot,
) -> Result<String> {
    let mut script = String::new();
    for name in protected_environment_names() {
        let text = environment
            .value(name)
            .map(|value| {
                value
                    .to_str()
                    .with_context(|| format!("non-UTF-8 startup environment value: {name}"))
            })
            .transpose()?;
        let statement = match shell {
            ShellChoice::PowerShell => format!(
                "[Environment]::SetEnvironmentVariable('{name}', {})",
                text.map_or_else(|| "$null".to_owned(), quote::powershell_string),
            ),
            ShellChoice::Bash | ShellChoice::Zsh => text.map_or_else(
                || format!("builtin unset {name}"),
                |value| format!("builtin export {name}={}", quote::posix_string(value)),
            ),
            ShellChoice::NuShell => text.map_or_else(
                || format!("hide-env --ignore-errors {name}"),
                |value| format!("$env.{name} = {}", quote::nushell_string(value)),
            ),
            ShellChoice::Cmd => {
                let content = text.unwrap_or_default();
                ensure!(
                    !content.contains(['\r', '\n', '"']),
                    "invalid CMD startup environment value: {name}"
                );
                format!("set \"{name}={}\"", content.replace('%', "%%"))
            }
            ShellChoice::Python => text.map_or_else(
                || Ok(format!("os_@VAR_SUFFIX@.environ.pop({name:?}, None)")),
                |value| {
                    sonic_rs::to_string(value)
                        .map(|encoded| format!("os_@VAR_SUFFIX@.environ[{name:?}] = {encoded}"))
                },
            )?,
            ShellChoice::Bun => bail!("Bun has no injected Shell Profile loader"),
        };
        script.push_str(&statement);
        script.push('\n');
    }
    Ok(script)
}
