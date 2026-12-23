mod invoker;
mod runner;
use crate::foundation::contract::HELPER_EXECUTABLE_ENV;
use crate::shell::shims::{SESSION_ROOT_ENV, SHIM_DIR_ENV};
#[cfg(unix)]
pub(in crate::shell) fn bash_wrapper() -> String {
    wrapper("builtin unset HISTFILE", "")
}
pub(in crate::shell) fn zsh_wrapper() -> String {
    wrapper(
        "unset HISTFILE
HISTSIZE=0
SAVEHIST=0
setopt no_append_history
setopt no_share_history
setopt no_inc_append_history
fc -p /dev/null 0 0 2> /dev/null || true
unset HISTFILE",
        "    emulate -L zsh\n    setopt sh_word_split\n",
    )
}
fn wrapper(initialization: &str, local_options: &str) -> String {
    format!(
        r#"{initialization}
{paths}
helper_path_@VAR_SUFFIX@="$(functerm_posix_path "${{{HELPER_EXECUTABLE_ENV}}}")" || return 1
session_root_path_@VAR_SUFFIX@="$(functerm_posix_path "${{{SESSION_ROOT_ENV}}}")" || return 1
shim_path_@VAR_SUFFIX@="$(functerm_posix_path "${{{SHIM_DIR_ENV}}}")" || return 1
readonly helper_path_@VAR_SUFFIX@ session_root_path_@VAR_SUFFIX@ shim_path_@VAR_SUFFIX@
functerm_ensure_shim_path() {{
{local_options}    local new_path_@VAR_SUFFIX@="$shim_path_@VAR_SUFFIX@"
    local IFS=:
    local entry_@VAR_SUFFIX@
    for entry_@VAR_SUFFIX@ in ${{PATH-}}; do
        if [ "$entry_@VAR_SUFFIX@" != "$shim_path_@VAR_SUFFIX@" ]; then
            new_path_@VAR_SUFFIX@="$new_path_@VAR_SUFFIX@:$entry_@VAR_SUFFIX@"
        fi
    done
    export PATH="$new_path_@VAR_SUFFIX@"
}}
functerm_ensure_shim_path
{helpers}
functerm_complete_exit() {{
    local exit_code_@VAR_SUFFIX@="$1"
    if [ -z "${{command_id_@VAR_SUFFIX@-}}" ] || [ -z "${{native_directory_@VAR_SUFFIX@-}}" ]; then
        return 0
    fi
    functerm_publish_done "$command_id_@VAR_SUFFIX@" "$exit_code_@VAR_SUFFIX@" "$native_directory_@VAR_SUFFIX@" true
}}
trap 'functerm_complete_exit "$?"' EXIT
functerm_dispatch_source() {{ builtin printf '%s=%s\n%s' 'previous_status_@VAR_SUFFIX@' "$1" {dispatcher}; }}
"#,
        paths = PATH_HELPERS,
        helpers = runner::helpers(local_options),
        dispatcher = crate::shell::quote::posix_string(&invoker::script()),
    )
}
#[cfg(unix)]
const PATH_HELPERS: &str = r#"functerm_posix_path() { builtin printf '%s' "$1"; }
functerm_native_cwd() { builtin printf '%s' "$PWD"; }
functerm_terminal_helper() { "$@" < /dev/null; }"#;
#[cfg(windows)]
const PATH_HELPERS: &str = r#"cygpath_@VAR_SUFFIX@="$(builtin whence -p cygpath)" || return 1
cat_@VAR_SUFFIX@="$(builtin whence -p cat)" || return 1
readonly cygpath_@VAR_SUFFIX@ cat_@VAR_SUFFIX@
functerm_posix_path() { "$cygpath_@VAR_SUFFIX@" -u "$1"; }
functerm_native_cwd() { "$cygpath_@VAR_SUFFIX@" -m "$PWD"; }
functerm_terminal_helper() (
    builtin set -o pipefail
    "$@" --stdio < /dev/null 2>&1 | "$cat_@VAR_SUFFIX@" > /dev/tty
)"#;
