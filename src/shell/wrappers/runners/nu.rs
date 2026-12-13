use super::super::variables;
use crate::foundation::contract::{
    COMMAND_DIRECTORY_ENV, COMMAND_FILE, COMMAND_ID_ENV, DISPATCH_FILE, NUSHELL_SUBMISSION_FILE,
};
pub(in crate::shell) fn wrapper() -> String {
    let protected = variables::nushell_protected_environment_names();
    format!("let protected_environment_@VAR_SUFFIX@ = ($env | select --optional {protected})
def --wrapped functerm_helper [...arguments_@VAR_SUFFIX@] {{
    let result_@VAR_SUFFIX@ = (^$helper_path_@VAR_SUFFIX@ ...$arguments_@VAR_SUFFIX@ | complete)
    if $result_@VAR_SUFFIX@.exit_code != 0 {{
        error make {{msg: $result_@VAR_SUFFIX@.stderr}}
    }}
    if ($result_@VAR_SUFFIX@.stderr | is-not-empty) {{ print --stderr $result_@VAR_SUFFIX@.stderr }}
    $result_@VAR_SUFFIX@.stdout
}}
def --env functerm_begin [] {{
    let dispatch_@VAR_SUFFIX@ = $env.FUNCTERM_FRAME_STATE | path join '{DISPATCH_FILE}'
    if not ($dispatch_@VAR_SUFFIX@ | path exists) {{ return }}
    let receipt_@VAR_SUFFIX@ = functerm_helper internal-claim-command --session-root $env.FUNCTERM_SESSION_ROOT --shell nu | from json
    let directory_@VAR_SUFFIX@ = $receipt_@VAR_SUFFIX@.directory | path expand
    {{
        id: $receipt_@VAR_SUFFIX@.command_id, directory: $directory_@VAR_SUFFIX@,
        previous_id: $env.{COMMAND_ID_ENV}?, previous_directory: $env.{COMMAND_DIRECTORY_ENV}?,
        started: (date now)
    }} | to nuon | save --force --raw $active_command_@VAR_SUFFIX@
    $env.{COMMAND_ID_ENV} = $receipt_@VAR_SUFFIX@.command_id
    $env.{COMMAND_DIRECTORY_ENV} = $directory_@VAR_SUFFIX@
    ensure_nushell_shims
    cd $receipt_@VAR_SUFFIX@.working_directory
    functerm_helper internal-write-start --command-id $receipt_@VAR_SUFFIX@.command_id --directory $directory_@VAR_SUFFIX@ | ignore
    cp --force ($directory_@VAR_SUFFIX@ | path join '{COMMAND_FILE}') ($directory_@VAR_SUFFIX@ | path join '{NUSHELL_SUBMISSION_FILE}')
}}
def --env functerm_finish [requested_exit_@VAR_SUFFIX@: int = -1] {{
    let status_@VAR_SUFFIX@ = $env.LAST_EXIT_CODE? | default 0
    let state_file_@VAR_SUFFIX@ = $active_command_@VAR_SUFFIX@
    if not ($state_file_@VAR_SUFFIX@ | path exists) {{ return }}
    let state_@VAR_SUFFIX@ = open --raw $state_file_@VAR_SUFFIX@ | from nuon
    let exit_code_@VAR_SUFFIX@ = if $requested_exit_@VAR_SUFFIX@ >= 0 {{ $requested_exit_@VAR_SUFFIX@ }} else {{ $status_@VAR_SUFFIX@ }}
    let elapsed_@VAR_SUFFIX@ = ((date now) - $state_@VAR_SUFFIX@.started) | into string
    let cwd_@VAR_SUFFIX@ = $env.PWD
    load-env $protected_environment_@VAR_SUFFIX@
    rm $state_file_@VAR_SUFFIX@
    if ($state_@VAR_SUFFIX@.previous_id | is-empty) {{
        hide-env --ignore-errors {COMMAND_ID_ENV}
    }} else {{
        $env.{COMMAND_ID_ENV} = $state_@VAR_SUFFIX@.previous_id
    }}
    if ($state_@VAR_SUFFIX@.previous_directory | is-empty) {{
        hide-env --ignore-errors {COMMAND_DIRECTORY_ENV}
    }} else {{
        $env.{COMMAND_DIRECTORY_ENV} = $state_@VAR_SUFFIX@.previous_directory
    }}
    ensure_nushell_shims
    functerm_helper internal-write-done --command-id $state_@VAR_SUFFIX@.id --exit-code $exit_code_@VAR_SUFFIX@ --time-consumption $elapsed_@VAR_SUFFIX@ --cwd $cwd_@VAR_SUFFIX@ --directory $state_@VAR_SUFFIX@.directory --session-exit ($requested_exit_@VAR_SUFFIX@ >= 0) | ignore
}}
def --env ensure_nushell_shims [] {{
    let shim_@VAR_SUFFIX@ = $env.FUNCTERM_SHIM_DIR
    $env.PATH = ($env.PATH | where {{|entry_@VAR_SUFFIX@| $entry_@VAR_SUFFIX@ != $shim_@VAR_SUFFIX@ }} | prepend $shim_@VAR_SUFFIX@)
}}
def exit [code_@VAR_SUFFIX@: int = 0, --abort] {{
    functerm_finish $code_@VAR_SUFFIX@
    %exit $code_@VAR_SUFFIX@ --abort=$abort
}}
")
}
