use crate::foundation::contract::{COMMAND_DIRECTORY_ENV, COMMAND_ID_ENV};
pub(super) fn helpers(emulate: &str) -> String {
    format!(
        r#"functerm_restore_command_environment() {{
{emulate}    if [[ "$1" == 1 ]]; then
        export {COMMAND_ID_ENV}="$2"
    else
        unset {COMMAND_ID_ENV}
    fi
    if [[ "$3" == 1 ]]; then
        export {COMMAND_DIRECTORY_ENV}="$4"
    else
        unset {COMMAND_DIRECTORY_ENV}
    fi
}}
functerm_publish_done() {{
{emulate}    local command_id_@VAR_SUFFIX@="$1"
    local exit_code_@VAR_SUFFIX@="$2"
    local native_directory_@VAR_SUFFIX@="$3"
    local shell_exit_@VAR_SUFFIX@="$4"
    local cwd_@VAR_SUFFIX@
    local replay_@VAR_SUFFIX@=''
    if [ "${{separate_output_@VAR_SUFFIX@-0}}" = 1 ]; then
        replay_@VAR_SUFFIX@=--replay-output
    fi
    cwd_@VAR_SUFFIX@="$(functerm_native_cwd)" || return 1
    functerm_terminal_helper "$helper_path_@VAR_SUFFIX@" internal-write-done \
        --command-id "$command_id_@VAR_SUFFIX@" \
        --exit-code "$exit_code_@VAR_SUFFIX@" \
        --cwd "$cwd_@VAR_SUFFIX@" \
        --session-exit "$shell_exit_@VAR_SUFFIX@" \
        --directory "$native_directory_@VAR_SUFFIX@" $replay_@VAR_SUFFIX@
}}
functerm_restore_status() {{ return "$1"; }}"#,
    )
}
