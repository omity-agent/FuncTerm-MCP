use super::{DriverStartup, StartupContext, os_strings_lower};
use crate::shell::quote;
use crate::shell::shims::CURRENT_SHELL_ENV;
use crate::shell::wrappers::{VariableNamespace, bash_wrapper, startup_environment, zsh_wrapper};
use anyhow::{Context as _, Result};
pub(super) fn interactive_arguments(
    choice: crate::shell::ShellChoice,
    arguments: &[std::ffi::OsString],
) -> bool {
    let Some(values) = os_strings_lower(arguments) else {
        return false;
    };
    values.iter().all(|value| {
        matches!(value.as_str(), "-i" | "-l" | "--login")
            || (choice == crate::shell::ShellChoice::Bash
                && matches!(value.as_str(), "--noprofile" | "--norc"))
            || (choice == crate::shell::ShellChoice::Zsh
                && matches!(value.as_str(), "--no-rcs" | "-f"))
    })
}
pub(super) fn bash_startup(context: StartupContext<'_>) -> Result<DriverStartup> {
    let init_path = context.startup_directory.join("bash_init.sh");
    let profile = if context.load_profile {
        "if builtin test -f \"$HOME/.bashrc\"; then\n    builtin source \"$HOME/.bashrc\"\nfi\n"
    } else {
        ""
    };
    let guard = r#"if [[ $- == *e* ]]; then
    printf '%s\n' 'FuncTerm: disabling errexit to preserve command completion reporting' >&2
    builtin set +o errexit
fi
aliases_enabled_@VAR_SUFFIX@=0
if builtin shopt -q expand_aliases; then aliases_enabled_@VAR_SUFFIX@=1; fi
    builtin shopt -u expand_aliases
    builtin bind '"\C-j": accept-line'
    "#;
    let restore = "if builtin test \"$aliases_enabled_@VAR_SUFFIX@\" = 1; then builtin shopt -s expand_aliases; fi\nbuiltin unset aliases_enabled_@VAR_SUFFIX@\n";
    let initialization = initialization_script(context, "bash", &bash_wrapper(), ">", restore)?;
    let style = if context.ignore_shell_style {
        BASH_PLAIN_STYLE
    } else {
        ""
    };
    let script = format!(
        "{profile}{style}{guard}{initialization}\nPS1='\\[\\e]9999;FuncTerm;prompt;{};$(functerm_native_cwd)\\e\\\\\\]'\"$PS1\"\n",
        context.frame_id
    );
    fs_err::write(&init_path, VariableNamespace::new().render(&script))?;
    Ok(DriverStartup {
        args: vec![
            "--noprofile".to_owned(),
            "--rcfile".to_owned(),
            quote::native_path(&init_path)?,
            "-i".to_owned(),
        ],
        env: Vec::new(),
    })
}
pub(super) fn zsh_startup(context: StartupContext<'_>) -> Result<DriverStartup> {
    let init_path = context.startup_directory.join(".zshrc");
    let namespace = VariableNamespace::new();
    let original = context
        .environment
        .value("ZDOTDIR")
        .map(|value| {
            value
                .to_str()
                .context("ZDOTDIR is not valid UTF-8")
                .map(|text| format!("builtin export ZDOTDIR={}\n", quote::posix_string(text)))
        })
        .transpose()?
        .unwrap_or_else(|| "builtin unset ZDOTDIR\n".to_owned());
    let env_profile = if context.load_profile {
        "if builtin test -f \"${ZDOTDIR-$HOME}/.zshenv\"; then\n    builtin source \"${ZDOTDIR-$HOME}/.zshenv\"\nfi\n"
    } else {
        "builtin unsetopt globalrcs\n"
    };
    let env_script = format!(
        "{original}{env_profile}builtin typeset -g user_zdotdir_@VAR_SUFFIX@=\"${{ZDOTDIR-}}\"\nbuiltin typeset -g zdotdir_set_@VAR_SUFFIX@=\"${{ZDOTDIR+x}}\"\nbuiltin export ZDOTDIR={}\nbuiltin setopt rcs\n",
        quote::posix_string(&quote::native_path(context.startup_directory)?),
    );
    fs_err::write(
        context.startup_directory.join(".zshenv"),
        namespace.render(&env_script),
    )?;
    let rc_profile = if context.load_profile {
        "if builtin test -f \"${ZDOTDIR-$HOME}/.zshrc\"; then\n    builtin source \"${ZDOTDIR-$HOME}/.zshrc\"\nfi\n"
    } else {
        ""
    };
    let guard = format!(
        "if builtin test \"$zdotdir_set_@VAR_SUFFIX@\" = x; then\n    builtin export ZDOTDIR=\"$user_zdotdir_@VAR_SUFFIX@\"\nelse\n    builtin unset ZDOTDIR\nfi\nbuiltin unset user_zdotdir_@VAR_SUFFIX@ zdotdir_set_@VAR_SUFFIX@\n{rc_profile}{style}builtin typeset aliases_enabled_@VAR_SUFFIX@=0\nif [[ -o aliases ]]; then aliases_enabled_@VAR_SUFFIX@=1; fi\nbuiltin setopt noaliases\nbuiltin bindkey '^J' accept-line\n",
        style = if context.ignore_shell_style {
            ZSH_PLAIN_STYLE
        } else {
            ""
        },
    );
    let restore = "if builtin test \"$aliases_enabled_@VAR_SUFFIX@\" = 1; then builtin setopt aliases; fi\nbuiltin unset aliases_enabled_@VAR_SUFFIX@\n";
    let initialization = initialization_script(context, "zsh", &zsh_wrapper(), ">|", restore)?;
    fs_err::write(
        &init_path,
        namespace.render(&format!(
            "{guard}{initialization}\nPS1=$'%{{\\e]9999;FuncTerm;prompt;{};%/\\e\\\\%}}'\"$PS1\"\n",
            context.frame_id
        )),
    )?;
    Ok(DriverStartup {
        args: vec!["-i".to_owned()],
        env: vec![(
            "ZDOTDIR".to_owned(),
            quote::native_path(context.startup_directory)?,
        )],
    })
}
const BASH_PLAIN_STYLE: &str = "builtin export NO_COLOR=1
builtin unset PROMPT_COMMAND
builtin export PS0=''
builtin export PS1='> '
builtin export PS2='> '
builtin export PS4='+ '
";
const ZSH_PLAIN_STYLE: &str = "builtin export NO_COLOR=1
builtin typeset -ga precmd_functions=()
builtin typeset -ga preexec_functions=()
builtin export PROMPT='> '
builtin export RPROMPT=''
builtin export PS1='> '
builtin export RPS1=''
builtin export PS2='> '
builtin export PS3='> '
builtin export PS4='+ '
";
fn initialization_script(
    context: StartupContext<'_>,
    shell: &str,
    wrapper: &str,
    overwrite: &str,
    restore_options: &str,
) -> Result<String> {
    let choice = if shell == "bash" {
        crate::shell::ShellChoice::Bash
    } else {
        crate::shell::ShellChoice::Zsh
    };
    let initialization = format!(
        "{}\nexport {CURRENT_SHELL_ENV}={shell}\n{wrapper}\n{restore_options}cwd_@VAR_SUFFIX@=$(functerm_posix_path {}) || exit 1\nready_file_@VAR_SUFFIX@=$(functerm_posix_path {}) || exit 1\nbuiltin cd \"$cwd_@VAR_SUFFIX@\"\n: {overwrite} \"$ready_file_@VAR_SUFFIX@\"\n",
        startup_environment(choice, context.environment)?,
        quote::posix_string(&quote::native_path(context.cwd)?),
        quote::posix_string(&quote::native_path(context.ready_file)?)
    );
    Ok(initialization)
}
