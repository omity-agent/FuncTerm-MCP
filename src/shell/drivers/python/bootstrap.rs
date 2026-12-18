use super::StartupContext;
use crate::foundation::contract::{
    COMMAND_DIRECTORY_ENV, COMMAND_ID_ENV, STDERR_FILE, STDOUT_FILE,
};
use anyhow::{Context as _, Result};
pub(super) fn script(context: StartupContext<'_>) -> Result<String> {
    let cwd = python_string(context.cwd)?;
    let channel = super::connection::SOURCE;
    let profile = if context.load_profile {
        r#"startup_file_@VAR_SUFFIX@ = os_@VAR_SUFFIX@.environ.get("PYTHONSTARTUP")
if startup_file_@VAR_SUFFIX@:
    with open(startup_file_@VAR_SUFFIX@, "rb") as startup_source_@VAR_SUFFIX@:
        exec(compile(startup_source_@VAR_SUFFIX@.read(), startup_file_@VAR_SUFFIX@, "exec"), globals())
"#
    } else {
        ""
    };
    let protected_environment = crate::shell::wrappers::startup_environment(
        crate::shell::ShellChoice::Python,
        context.environment,
    )?;
    let style = if context.ignore_shell_style {
        "os_@VAR_SUFFIX@.environ[\"NO_COLOR\"] = \"1\"\nos_@VAR_SUFFIX@.environ[\"PYTHON_COLORS\"] = \"0\"\nsys_@VAR_SUFFIX@.ps1 = \">>> \"\nsys_@VAR_SUFFIX@.ps2 = \"... \"\n"
    } else {
        ""
    };
    let evaluation = super::evaluation::SCRIPT;
    let protected = crate::shell::wrappers::quoted_protected_environment_names();
    let bootstrap = format!(
        r#"import ast as ast_@VAR_SUFFIX@
import code as console_@VAR_SUFFIX@
import contextlib as contextlib_@VAR_SUFFIX@
import json as json_@VAR_SUFFIX@
import os as os_@VAR_SUFFIX@
import pathlib as pathlib_@VAR_SUFFIX@
import sys as sys_@VAR_SUFFIX@
import time as time_@VAR_SUFFIX@
{profile}{protected_environment}{style}
os_@VAR_SUFFIX@.chdir({cwd})
os_@VAR_SUFFIX@.environ["FUNCTERM_CURRENT_SHELL"] = "python"
if os_@VAR_SUFFIX@.name == "nt":
    import ctypes as ctypes_@VAR_SUFFIX@
    import msvcrt as msvcrt_@VAR_SUFFIX@
    kernel_@VAR_SUFFIX@ = ctypes_@VAR_SUFFIX@.WinDLL("kernel32", use_last_error=True)
    kernel_@VAR_SUFFIX@.SetConsoleTitleW.argtypes = [ctypes_@VAR_SUFFIX@.c_wchar_p]
    set_std_handle_@VAR_SUFFIX@ = kernel_@VAR_SUFFIX@.SetStdHandle
    set_std_handle_@VAR_SUFFIX@.argtypes = [ctypes_@VAR_SUFFIX@.c_uint32, ctypes_@VAR_SUFFIX@.c_void_p]
    set_std_handle_@VAR_SUFFIX@.restype = ctypes_@VAR_SUFFIX@.c_int
def sync_handles_@VAR_SUFFIX@():
    if os_@VAR_SUFFIX@.name == "nt":
        for descriptor_@VAR_SUFFIX@, standard_@VAR_SUFFIX@ in [(1, -11), (2, -12)]:
            if not set_std_handle_@VAR_SUFFIX@(standard_@VAR_SUFFIX@, msvcrt_@VAR_SUFFIX@.get_osfhandle(descriptor_@VAR_SUFFIX@)):
                raise ctypes_@VAR_SUFFIX@.WinError(ctypes_@VAR_SUFFIX@.get_last_error())
{channel}
def prepend_shim_@VAR_SUFFIX@():
    shim_@VAR_SUFFIX@ = os_@VAR_SUFFIX@.environ["FUNCTERM_SHIM_DIR"]
    path_@VAR_SUFFIX@ = os_@VAR_SUFFIX@.environ.get("PATH", "")
    entries_@VAR_SUFFIX@ = [entry_@VAR_SUFFIX@ for entry_@VAR_SUFFIX@ in path_@VAR_SUFFIX@.split(os_@VAR_SUFFIX@.pathsep) if entry_@VAR_SUFFIX@ and entry_@VAR_SUFFIX@ != shim_@VAR_SUFFIX@]
    os_@VAR_SUFFIX@.environ["PATH"] = os_@VAR_SUFFIX@.pathsep.join([shim_@VAR_SUFFIX@, *entries_@VAR_SUFFIX@])
{evaluation}
@contextlib_@VAR_SUFFIX@.contextmanager
def redirect_output_@VAR_SUFFIX@(stdout_file_@VAR_SUFFIX@, stderr_file_@VAR_SUFFIX@):
    sys_@VAR_SUFFIX@.stdout.flush()
    sys_@VAR_SUFFIX@.stderr.flush()
    saved_stdout_@VAR_SUFFIX@ = os_@VAR_SUFFIX@.dup(1)
    saved_stderr_@VAR_SUFFIX@ = os_@VAR_SUFFIX@.dup(2)
    try:
        with stdout_file_@VAR_SUFFIX@.open("w", encoding="utf-8") as stdout_@VAR_SUFFIX@, stderr_file_@VAR_SUFFIX@.open("w", encoding="utf-8") as stderr_@VAR_SUFFIX@:
            os_@VAR_SUFFIX@.dup2(stdout_@VAR_SUFFIX@.fileno(), 1)
            os_@VAR_SUFFIX@.dup2(stderr_@VAR_SUFFIX@.fileno(), 2)
            sync_handles_@VAR_SUFFIX@()
            with contextlib_@VAR_SUFFIX@.redirect_stdout(stdout_@VAR_SUFFIX@), contextlib_@VAR_SUFFIX@.redirect_stderr(stderr_@VAR_SUFFIX@):
                yield
            stdout_@VAR_SUFFIX@.flush()
            stderr_@VAR_SUFFIX@.flush()
    finally:
        os_@VAR_SUFFIX@.dup2(saved_stdout_@VAR_SUFFIX@, 1)
        os_@VAR_SUFFIX@.dup2(saved_stderr_@VAR_SUFFIX@, 2)
        sync_handles_@VAR_SUFFIX@()
        os_@VAR_SUFFIX@.close(saved_stdout_@VAR_SUFFIX@)
        os_@VAR_SUFFIX@.close(saved_stderr_@VAR_SUFFIX@)
def dispatch_@VAR_SUFFIX@(receipt_@VAR_SUFFIX@):
    command_id_@VAR_SUFFIX@ = receipt_@VAR_SUFFIX@["command_id"]
    directory_@VAR_SUFFIX@ = pathlib_@VAR_SUFFIX@.Path(receipt_@VAR_SUFFIX@["directory"])
    source_@VAR_SUFFIX@ = receipt_@VAR_SUFFIX@["source"]
    working_directory_@VAR_SUFFIX@ = receipt_@VAR_SUFFIX@["working_directory"]
    stdout_file_@VAR_SUFFIX@ = directory_@VAR_SUFFIX@ / "{STDOUT_FILE}"
    stderr_file_@VAR_SUFFIX@ = directory_@VAR_SUFFIX@ / "{STDERR_FILE}"
    previous_id_@VAR_SUFFIX@ = os_@VAR_SUFFIX@.environ.get("{COMMAND_ID_ENV}")
    previous_directory_@VAR_SUFFIX@ = os_@VAR_SUFFIX@.environ.get("{COMMAND_DIRECTORY_ENV}")
    protected_environment_@VAR_SUFFIX@ = {{
        name_@VAR_SUFFIX@: value_@VAR_SUFFIX@
        for name_@VAR_SUFFIX@, value_@VAR_SUFFIX@ in os_@VAR_SUFFIX@.environ.items()
        if name_@VAR_SUFFIX@.upper() in {{{protected}}}
    }}
    os_@VAR_SUFFIX@.environ["{COMMAND_ID_ENV}"] = command_id_@VAR_SUFFIX@
    os_@VAR_SUFFIX@.environ["{COMMAND_DIRECTORY_ENV}"] = str(directory_@VAR_SUFFIX@)
    exit_code_@VAR_SUFFIX@ = 0
    session_exit_@VAR_SUFFIX@ = False
    started_@VAR_SUFFIX@ = time_@VAR_SUFFIX@.perf_counter()
    try:
        prepend_shim_@VAR_SUFFIX@()
        os_@VAR_SUFFIX@.chdir(working_directory_@VAR_SUFFIX@)
        if os_@VAR_SUFFIX@.name == "nt" and not kernel_@VAR_SUFFIX@.SetConsoleTitleW(receipt_@VAR_SUFFIX@["title"]):
            raise ctypes_@VAR_SUFFIX@.WinError(ctypes_@VAR_SUFFIX@.get_last_error())
        emit_@VAR_SUFFIX@(receipt_@VAR_SUFFIX@["start"])
        with contextlib_@VAR_SUFFIX@.ExitStack() as output_context_@VAR_SUFFIX@:
            if receipt_@VAR_SUFFIX@["separate_output"]:
                output_context_@VAR_SUFFIX@.enter_context(redirect_output_@VAR_SUFFIX@(stdout_file_@VAR_SUFFIX@, stderr_file_@VAR_SUFFIX@))
            try:
                exit_code_@VAR_SUFFIX@ = interpreter_@VAR_SUFFIX@.execute(source_@VAR_SUFFIX@)
            except SystemExit as system_exit_@VAR_SUFFIX@:
                system_exit_code_@VAR_SUFFIX@ = system_exit_@VAR_SUFFIX@.code
                if system_exit_code_@VAR_SUFFIX@ is None:
                    exit_code_@VAR_SUFFIX@ = 0
                elif isinstance(system_exit_code_@VAR_SUFFIX@, int):
                    exit_code_@VAR_SUFFIX@ = system_exit_code_@VAR_SUFFIX@
                else:
                    exit_code_@VAR_SUFFIX@ = 1
                    print(system_exit_code_@VAR_SUFFIX@, file=sys_@VAR_SUFFIX@.stderr)
                session_exit_@VAR_SUFFIX@ = True
            except KeyboardInterrupt:
                exit_code_@VAR_SUFFIX@ = 130
            except BaseException:
                exit_code_@VAR_SUFFIX@ = 1
                import traceback as traceback_@VAR_SUFFIX@
                traceback_@VAR_SUFFIX@.print_exc()
    finally:
        os_@VAR_SUFFIX@.environ.update(protected_environment_@VAR_SUFFIX@)
        prepend_shim_@VAR_SUFFIX@()
        elapsed_@VAR_SUFFIX@ = max(1, round((time_@VAR_SUFFIX@.perf_counter() - started_@VAR_SUFFIX@) * 1000))
        if receipt_@VAR_SUFFIX@["separate_output"]:
            for stream_@VAR_SUFFIX@ in (stdout_file_@VAR_SUFFIX@, stderr_file_@VAR_SUFFIX@):
                with stream_@VAR_SUFFIX@.open("rb") as replay_@VAR_SUFFIX@:
                    shutil_@VAR_SUFFIX@.copyfileobj(replay_@VAR_SUFFIX@, sys_@VAR_SUFFIX@.stdout.buffer)
        exchange_@VAR_SUFFIX@(action="Finish", id=command_id_@VAR_SUFFIX@, code=exit_code_@VAR_SUFFIX@, exit=session_exit_@VAR_SUFFIX@, elapsed=f"{{elapsed_@VAR_SUFFIX@}}ms", cwd=os_@VAR_SUFFIX@.getcwd())
        if previous_id_@VAR_SUFFIX@ is None:
            os_@VAR_SUFFIX@.environ.pop("{COMMAND_ID_ENV}", None)
        else:
            os_@VAR_SUFFIX@.environ["{COMMAND_ID_ENV}"] = previous_id_@VAR_SUFFIX@
        if previous_directory_@VAR_SUFFIX@ is None:
            os_@VAR_SUFFIX@.environ.pop("{COMMAND_DIRECTORY_ENV}", None)
        else:
            os_@VAR_SUFFIX@.environ["{COMMAND_DIRECTORY_ENV}"] = previous_directory_@VAR_SUFFIX@
    if session_exit_@VAR_SUFFIX@:
        sys_@VAR_SUFFIX@.stdout.flush()
        sys_@VAR_SUFFIX@.stderr.flush()
        raise SystemExit(exit_code_@VAR_SUFFIX@)
exchange_@VAR_SUFFIX@(action="Ready")
while True:
    emit_@VAR_SUFFIX@(getattr(sys_@VAR_SUFFIX@, "ps1", ">>> "))
    dispatch_@VAR_SUFFIX@(exchange_@VAR_SUFFIX@(action="Claim"))"#
    );
    Ok(crate::shell::wrappers::VariableNamespace::new().render(&bootstrap))
}
fn python_string(path: &std::path::Path) -> Result<String> {
    sonic_rs::to_string(&crate::foundation::filesystem::path_text(
        path,
        "Python bootstrap path",
    )?)
    .context("failed to encode Python bootstrap path")
}
