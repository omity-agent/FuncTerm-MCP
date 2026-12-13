mod dialect;
mod dispatch;
mod runner;
use crate::foundation::contract::{CLAIM_RECEIPT_FILE, HELPER_EXECUTABLE_ENV};
use crate::shell::shims::{FRAME_STATE_ENV, SESSION_ROOT_ENV, SHIM_DIR_ENV};
pub(super) use dialect::PosixDialect;
pub(in crate::shell) use dispatch::script as posix_dispatch_script;
pub(in crate::shell) fn bash_wrapper() -> String {
    let wrapper = format!(
        "set +o history
	unset HISTFILE
export HISTSIZE=0
export HISTFILESIZE=0
history -c
	{path}
    {shim_path}
		{command}
        {exit_hook}
	",
        path = path_function(false),
        shim_path = shim_path_function(false),
        command = runner::helpers(PosixDialect::Bash),
        exit_hook = EXIT_HOOK,
    );
    with_dispatcher(&wrapper, false)
}
pub(in crate::shell) fn zsh_wrapper() -> String {
    let wrapper = format!(
        "unset HISTFILE
	HISTSIZE=0
	SAVEHIST=0
	setopt no_append_history
	setopt no_share_history
	setopt no_inc_append_history
	fc -p /dev/null 0 0 2> /dev/null || true
	unset HISTFILE
	{path}
	{shim_path}
		{command}
        {exit_hook}
	",
        path = path_function(true),
        shim_path = shim_path_function(true),
        command = runner::helpers(PosixDialect::Zsh),
        exit_hook = EXIT_HOOK,
    );
    with_dispatcher(&wrapper, true)
}
fn with_dispatcher(wrapper: &str, zsh: bool) -> String {
    format!(
        "{wrapper}\nfuncterm_dispatch_source() {{ builtin printf '%s=%s\\n%s' 'previous_status_@VAR_SUFFIX@' \"$1\" {}; }}\n",
        crate::shell::quote::posix_string(&posix_dispatch_script(zsh))
    )
}
const EXIT_HOOK: &str = r#"functerm_complete_exit() {
    local exit_code_@VAR_SUFFIX@="$1"
    if [ -z "${command_id_@VAR_SUFFIX@-}" ] || [ -z "${native_directory_@VAR_SUFFIX@-}" ]; then
        return 0
    fi
    functerm_publish_done "$command_id_@VAR_SUFFIX@" "$exit_code_@VAR_SUFFIX@" "$native_directory_@VAR_SUFFIX@" true
}
trap 'functerm_complete_exit "$?"' EXIT
"#;
pub(super) fn path_function(zsh: bool) -> String {
    let executable = if zsh {
        "builtin whence -p"
    } else {
        "builtin type -P"
    };
    let local_options = if zsh {
        "\n    emulate -L zsh\n    setopt sh_word_split"
    } else {
        ""
    };
    format!(
        r#"cygpath_@VAR_SUFFIX@="$({executable} cygpath)" || cygpath_@VAR_SUFFIX@=''
readonly cygpath_@VAR_SUFFIX@
cat_@VAR_SUFFIX@="$({executable} cat)" || {{
    builtin printf '%s\n' 'FuncTerm: terminal stream forwarder is unavailable' >&2
    return 1
}}
readonly cat_@VAR_SUFFIX@
functerm_posix_path() {{{local_options}
            local value_@VAR_SUFFIX@="$1"
            if [ -n "$cygpath_@VAR_SUFFIX@" ]; then
                "$cygpath_@VAR_SUFFIX@" -u "$value_@VAR_SUFFIX@"
	        return $?
	    fi
	    case "$value_@VAR_SUFFIX@" in
	        [A-Za-z]:\\*|[A-Za-z]:/*)
                    printf '%s\n' 'FuncTerm: Windows path conversion is unavailable' >&2
	            return 1
	            ;;
	    esac
	    printf '%s\n' "$value_@VAR_SUFFIX@"
}}
functerm_native_cwd() {{
    if [ -n "$cygpath_@VAR_SUFFIX@" ]; then
        "$cygpath_@VAR_SUFFIX@" -m "$PWD"
    else
        printf '%s' "$PWD"
    fi
}}
helper_path_@VAR_SUFFIX@="$(functerm_posix_path "${{{HELPER_EXECUTABLE_ENV}}}")" || return 1
session_root_path_@VAR_SUFFIX@="$(functerm_posix_path "${{{SESSION_ROOT_ENV}}}")" || return 1
shim_path_@VAR_SUFFIX@="$(functerm_posix_path "${{{SHIM_DIR_ENV}-}}")" || return 1
receipt_path_@VAR_SUFFIX@="$(functerm_posix_path "${{{FRAME_STATE_ENV}}}/{CLAIM_RECEIPT_FILE}")" || return 1
readonly helper_path_@VAR_SUFFIX@ session_root_path_@VAR_SUFFIX@ shim_path_@VAR_SUFFIX@ receipt_path_@VAR_SUFFIX@"#
    )
}
pub(super) fn shim_path_function(zsh: bool) -> String {
    let local_options = if zsh {
        "\n    emulate -L zsh\n    setopt sh_word_split"
    } else {
        ""
    };
    format!(
        r#"functerm_ensure_shim_path() {{{local_options}
    if [ -z "$shim_path_@VAR_SUFFIX@" ]; then
        return 0
    fi
	    local new_path_@VAR_SUFFIX@="$shim_path_@VAR_SUFFIX@"
	    local old_ifs_@VAR_SUFFIX@="$IFS"
	    local entry_@VAR_SUFFIX@
	    IFS=:
	    for entry_@VAR_SUFFIX@ in $PATH; do
	        if [ "$entry_@VAR_SUFFIX@" != "$shim_path_@VAR_SUFFIX@" ]; then
	            new_path_@VAR_SUFFIX@="$new_path_@VAR_SUFFIX@:$entry_@VAR_SUFFIX@"
	        fi
	    done
	    IFS="$old_ifs_@VAR_SUFFIX@"
	    export PATH="$new_path_@VAR_SUFFIX@"
}}
	functerm_ensure_shim_path"#
    )
}
