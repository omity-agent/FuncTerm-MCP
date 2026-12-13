use super::super::{VariableNamespace, variables};
use crate::foundation::contract::{
    CLAIM_RECEIPT_FILE, COMMAND_DIRECTORY_ENV, COMMAND_ID_ENV, COMMAND_SCRIPT_FILE,
    HELPER_EXECUTABLE_ENV, STDERR_FILE, STDOUT_FILE,
};
pub(in crate::shell) fn cmd_dispatcher() -> String {
    VariableNamespace::new().render(&format!(r#"@echo off
set "previous_status_@VAR_SUFFIX@=%ERRORLEVEL%"
set "receipt_file_@VAR_SUFFIX@=%FUNCTERM_FRAME_STATE%\{CLAIM_RECEIPT_FILE}"
"%{HELPER_EXECUTABLE_ENV}%" internal-claim-command --session-root "%FUNCTERM_SESSION_ROOT%" --shell cmd > "%receipt_file_@VAR_SUFFIX@%" || exit /b 1
set "command_id_@VAR_SUFFIX@="
set "directory_@VAR_SUFFIX@="
set "working_directory_@VAR_SUFFIX@="
set "separate_output_@VAR_SUFFIX@="
for /f "usebackq delims=" %%r in ("%receipt_file_@VAR_SUFFIX@%") do (
    if not defined command_id_@VAR_SUFFIX@ (
        set "command_id_@VAR_SUFFIX@=%%r"
    ) else if not defined directory_@VAR_SUFFIX@ (
        set "directory_@VAR_SUFFIX@=%%r"
    ) else if not defined working_directory_@VAR_SUFFIX@ (
        set "working_directory_@VAR_SUFFIX@=%%r"
    ) else (
        set "separate_output_@VAR_SUFFIX@=%%r"
    )
)
"%~dp0cmd_run.bat" "%command_id_@VAR_SUFFIX@%" "%directory_@VAR_SUFFIX@%" "%working_directory_@VAR_SUFFIX@%" "%separate_output_@VAR_SUFFIX@%" "%previous_status_@VAR_SUFFIX@%"
"#))
}
pub(in crate::shell) fn wrapper() -> String {
    let capture = variables::cmd_environment_capture();
    let restore = variables::cmd_environment_restore();
    let script = format!(
        r#"@echo off
if "%~1"=="--capture" goto capture_user_state
set "command_id_@VAR_SUFFIX@=%~1"
set "directory_@VAR_SUFFIX@=%~2"
set "working_directory_@VAR_SUFFIX@=%~3"
set "stdout_file_@VAR_SUFFIX@=%directory_@VAR_SUFFIX@%\{STDOUT_FILE}"
set "stderr_file_@VAR_SUFFIX@=%directory_@VAR_SUFFIX@%\{STDERR_FILE}"
set "script_file_@VAR_SUFFIX@=%directory_@VAR_SUFFIX@%\{COMMAND_SCRIPT_FILE}"
set "shell_exit_@VAR_SUFFIX@=false"
set "had_previous_command_id_@VAR_SUFFIX@="
set "had_previous_command_directory_@VAR_SUFFIX@="
if defined {COMMAND_ID_ENV} set "had_previous_command_id_@VAR_SUFFIX@=1"
if defined {COMMAND_DIRECTORY_ENV} set "had_previous_command_directory_@VAR_SUFFIX@=1"
set "previous_command_id_@VAR_SUFFIX@=%{COMMAND_ID_ENV}%"
set "previous_command_directory_@VAR_SUFFIX@=%{COMMAND_DIRECTORY_ENV}%"
set "{COMMAND_ID_ENV}=%command_id_@VAR_SUFFIX@%"
set "{COMMAND_DIRECTORY_ENV}=%directory_@VAR_SUFFIX@%"
cd /d "%working_directory_@VAR_SUFFIX@%"
if errorlevel 1 (
    call :publish_done 1
    call :restore_command_environment
    exit /b 1
)
call :prepend_functerm_paths
if errorlevel 1 (
    call :publish_done 1
    call :restore_command_environment
    exit /b 1
)
set > "%~dp0environment_before_file_@VAR_SUFFIX@.txt"
if "%~4"=="1" (
    "%FUNCTERM_REAL_CMD%" /D /Q /V:OFF /S /C ""%~f0" --capture "%~2" "%~5"" > "%~2\{STDOUT_FILE}" 2> "%~2\{STDERR_FILE}"
) else (
    "%FUNCTERM_REAL_CMD%" /D /Q /V:OFF /S /C ""%~f0" --capture "%~2" "%~5""
)
set "exit_code_@VAR_SUFFIX@=%ERRORLEVEL%"
if not exist "%~dp0exit_code_file_@VAR_SUFFIX@.txt" (
    set "shell_exit_@VAR_SUFFIX@=true"
    goto publish_result
)
if not exist "%~dp0cwd_after_file_@VAR_SUFFIX@.txt" (
    echo CMD worker did not publish its working directory 1>&2
    exit 1
)
if not exist "%~dp0environment_after_file_@VAR_SUFFIX@.txt" (
    echo CMD worker did not publish its environment 1>&2
    exit 1
)
{capture}
for /f "usebackq delims=" %%e in ("%~dp0environment_after_file_@VAR_SUFFIX@.txt") do set "%%e"
{restore}
set /p "exit_code_@VAR_SUFFIX@="<"%~dp0exit_code_file_@VAR_SUFFIX@.txt"
set /p "current_directory_@VAR_SUFFIX@="<"%~dp0cwd_after_file_@VAR_SUFFIX@.txt"
del /q "%~dp0environment_before_file_@VAR_SUFFIX@.txt" "%~dp0environment_after_file_@VAR_SUFFIX@.txt" "%~dp0protected_environment_file_@VAR_SUFFIX@.txt" "%~dp0exit_code_file_@VAR_SUFFIX@.txt" "%~dp0cwd_after_file_@VAR_SUFFIX@.txt"
cd /d "%current_directory_@VAR_SUFFIX@%"
call :prepend_functerm_paths
if errorlevel 1 set "exit_code_@VAR_SUFFIX@=1"
:publish_result
if "%~4"=="1" if exist "%stdout_file_@VAR_SUFFIX@%" type "%stdout_file_@VAR_SUFFIX@%"
if "%~4"=="1" if exist "%stderr_file_@VAR_SUFFIX@%" type "%stderr_file_@VAR_SUFFIX@%" 1>&2
call :publish_done %exit_code_@VAR_SUFFIX@%
if errorlevel 1 (
    call :restore_command_environment
    exit /b 1
)
call :restore_command_environment
if "%shell_exit_@VAR_SUFFIX@%"=="true" exit %exit_code_@VAR_SUFFIX@%
exit /b %exit_code_@VAR_SUFFIX@%
:capture_user_state
call :publish_start
if errorlevel 1 exit /b 1
"%FUNCTERM_REAL_CMD%" /D /Q /C exit %~3
call "%~2\{COMMAND_SCRIPT_FILE}"
> "%~dp0exit_code_file_@VAR_SUFFIX@.txt" echo %ERRORLEVEL%
cd > "%~dp0cwd_after_file_@VAR_SUFFIX@.txt"
set > "%~dp0environment_after_file_@VAR_SUFFIX@.txt" 2> nul
exit /b 0
:prepend_functerm_paths
"%{HELPER_EXECUTABLE_ENV}%" internal-cmd-path --startup-directory "%~dp0." > "%~dp0search_path_file_@VAR_SUFFIX@.txt"
if errorlevel 1 (
    del /q "%~dp0search_path_file_@VAR_SUFFIX@.txt"
    exit /b 1
)
for /f "usebackq delims=" %%p in ("%~dp0search_path_file_@VAR_SUFFIX@.txt") do set "PATH=%%p"
set "path_exit_code_@VAR_SUFFIX@=%ERRORLEVEL%"
del /q "%~dp0search_path_file_@VAR_SUFFIX@.txt"
exit /b %path_exit_code_@VAR_SUFFIX@%
:publish_done
if "%{HELPER_EXECUTABLE_ENV}%"=="" (
    echo {HELPER_EXECUTABLE_ENV} is not set 1>&2
    exit /b 1
)
"%{HELPER_EXECUTABLE_ENV}%" internal-write-done --command-id "%command_id_@VAR_SUFFIX@%" --exit-code "%~1" --session-exit %shell_exit_@VAR_SUFFIX@% --cwd "%CD:\=/%" --directory "%directory_@VAR_SUFFIX@%"
exit /b %ERRORLEVEL%
:publish_start
if "%{HELPER_EXECUTABLE_ENV}%"=="" (
    echo {HELPER_EXECUTABLE_ENV} is not set 1>&2
    exit /b 1
)
"%{HELPER_EXECUTABLE_ENV}%" internal-write-start --command-id "%command_id_@VAR_SUFFIX@%" --directory "%directory_@VAR_SUFFIX@%"
exit /b %ERRORLEVEL%
:restore_command_environment
if defined had_previous_command_id_@VAR_SUFFIX@ (
    set "{COMMAND_ID_ENV}=%previous_command_id_@VAR_SUFFIX@%"
) else (
    set "{COMMAND_ID_ENV}="
)
if defined had_previous_command_directory_@VAR_SUFFIX@ (
    set "{COMMAND_DIRECTORY_ENV}=%previous_command_directory_@VAR_SUFFIX@%"
) else (
    set "{COMMAND_DIRECTORY_ENV}="
)
exit /b 0
"#
    );
    VariableNamespace::new()
        .render(&script)
        .replace('\n', "\r\n")
}
