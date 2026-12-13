use super::super::variables;
use super::PosixDialect;
use crate::foundation::contract::{
    CLAIM_RECEIPT_FILE, COMMAND_DIRECTORY_ENV, COMMAND_FILE, COMMAND_ID_ENV,
    SESSION_COMMANDS_DIRECTORY, STDERR_FILE, STDOUT_FILE,
};
pub(in crate::shell) fn script(zsh: bool) -> String {
    let dialect = if zsh {
        PosixDialect::Zsh
    } else {
        PosixDialect::Bash
    };
    format!(
        r#"functerm_prepare_command() {{
    claim_error_@VAR_SUFFIX@="$("$helper_path_@VAR_SUFFIX@" internal-claim-command --session-root "$FUNCTERM_SESSION_ROOT" --shell "$FUNCTERM_CURRENT_SHELL" --output-file "$FUNCTERM_FRAME_STATE/{receipt}" < /dev/null 2>&1)" || {{
        builtin printf '%s\n' "$claim_error_@VAR_SUFFIX@" >&2
        return 1
    }}
    {{
        IFS= read -r -d '' command_id_@VAR_SUFFIX@ &&
        IFS= read -r -d '' native_directory_@VAR_SUFFIX@ &&
        IFS= read -r -d '' working_directory_@VAR_SUFFIX@ &&
        IFS= read -r -d '' separate_output_@VAR_SUFFIX@
    }} < "$receipt_path_@VAR_SUFFIX@" || return 1
    directory_@VAR_SUFFIX@="$session_root_path_@VAR_SUFFIX@/{commands}/$command_id_@VAR_SUFFIX@"
    working_directory_@VAR_SUFFIX@="$(functerm_posix_path "$working_directory_@VAR_SUFFIX@")" || return 1
    stdout_file_@VAR_SUFFIX@="$directory_@VAR_SUFFIX@/{stdout}"
    stderr_file_@VAR_SUFFIX@="$directory_@VAR_SUFFIX@/{stderr}"
    previous_command_id_@VAR_SUFFIX@="${{{command_id_env}-}}"
    previous_command_directory_@VAR_SUFFIX@="${{{command_dir_env}-}}"
    {previous_flags}
    {snapshot}
    export {command_id_env}="$command_id_@VAR_SUFFIX@"
    export {command_dir_env}="$directory_@VAR_SUFFIX@"
    functerm_ensure_shim_path || return 1
    script_@VAR_SUFFIX@="$(< "$directory_@VAR_SUFFIX@/{source}")" || return 1
    {cd} "$working_directory_@VAR_SUFFIX@" || return 1
    functerm_publish_start "$command_id_@VAR_SUFFIX@" "$native_directory_@VAR_SUFFIX@"
}}
functerm_finish_command() {{
    {restore}
    if [ "$?" -ne 0 ]; then
        printf '%s\n' 'failed to restore shell shim path' >&2
        exit_code_@VAR_SUFFIX@=1
    fi
    functerm_publish_done "$command_id_@VAR_SUFFIX@" "$exit_code_@VAR_SUFFIX@" "$native_directory_@VAR_SUFFIX@" false || return 1
    functerm_restore_command_environment \
        "$had_previous_command_id_@VAR_SUFFIX@" "$previous_command_id_@VAR_SUFFIX@" \
        "$had_previous_command_directory_@VAR_SUFFIX@" "$previous_command_directory_@VAR_SUFFIX@"
    unset command_id_@VAR_SUFFIX@ native_directory_@VAR_SUFFIX@
    return "$exit_code_@VAR_SUFFIX@"
}}
if functerm_prepare_command; then
    if [ "$separate_output_@VAR_SUFFIX@" = 1 ]; then
        {{
            functerm_restore_status "$previous_status_@VAR_SUFFIX@"
            builtin eval -- "$script_@VAR_SUFFIX@"
        }} >| "$stdout_file_@VAR_SUFFIX@" 2>| "$stderr_file_@VAR_SUFFIX@"
        exit_code_@VAR_SUFFIX@=$?
    else
        functerm_restore_status "$previous_status_@VAR_SUFFIX@"
        builtin eval -- "$script_@VAR_SUFFIX@"
        exit_code_@VAR_SUFFIX@=$?
    fi
    functerm_finish_command
fi
"#,
        receipt = CLAIM_RECEIPT_FILE,
        commands = SESSION_COMMANDS_DIRECTORY,
        stdout = STDOUT_FILE,
        stderr = STDERR_FILE,
        source = COMMAND_FILE,
        command_id_env = COMMAND_ID_ENV,
        command_dir_env = COMMAND_DIRECTORY_ENV,
        previous_flags = dialect.previous_flags(),
        snapshot = variables::posix_environment_snapshot(),
        restore = variables::posix_environment_restore(),
        cd = dialect.cd(),
    )
}
