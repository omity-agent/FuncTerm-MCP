use super::PosixDialect;
use crate::foundation::contract::{COMMAND_DIRECTORY_ENV, COMMAND_ID_ENV};
pub(super) fn helpers(dialect: PosixDialect) -> String {
    format!(
        r#"functerm_restore_command_environment() {{
{emulate}    if {test_one}; then
        export {command_id_env}="$2"
    else
        unset {command_id_env}
    fi
    if {test_three}; then
        export {command_dir_env}="$4"
    else
        unset {command_dir_env}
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
{publish_start}
functerm_terminal_helper() (
    builtin set -o pipefail
    "$@" --stdio < /dev/null 2>&1 | "$cat_@VAR_SUFFIX@" > /dev/tty
)
functerm_restore_status() {{ return "$1"; }}"#,
        emulate = dialect.emulate(),
        command_id_env = COMMAND_ID_ENV,
        command_dir_env = COMMAND_DIRECTORY_ENV,
        test_one = dialect.test_arg("1"),
        test_three = dialect.test_arg("3"),
        publish_start = publish_start(dialect),
    )
}
fn publish_start(dialect: PosixDialect) -> String {
    format!(
        r#"functerm_publish_start() {{
{emulate}    local command_id_@VAR_SUFFIX@="$1"
            local native_directory_@VAR_SUFFIX@="$2"
            functerm_terminal_helper "$helper_path_@VAR_SUFFIX@" internal-write-start \
                --command-id "$command_id_@VAR_SUFFIX@" \
                --directory "$native_directory_@VAR_SUFFIX@"
        }}"#,
        emulate = dialect.emulate(),
    )
}
