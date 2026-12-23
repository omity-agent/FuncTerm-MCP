mod redirection;
mod repl;
use anyhow::{Context as _, Result};
use niubash_runtime::Shell;
use rubash::{invocation::ShellInvocation, script_driver};
use std::path::PathBuf;
pub(super) fn run(arguments: &[std::ffi::OsString]) -> Result<i32> {
    let managed = matches!(arguments, [arg] if arg == crate::shell::shims::BASH_SESSION);
    niubash_runtime::console_guard::prefer_utf8_code_page();
    niubash_runtime::console_guard::enable_vt_output();
    niubash_runtime::ctrl_c::install();
    std::thread::Builder::new()
        .stack_size(512 * 1024 * 1024)
        .spawn(move || if managed { repl::serve() } else { invoke() })?
        .join()
        .map_err(|_panic| anyhow::anyhow!("Bash terminated unexpectedly"))?
}
fn invoke() -> Result<i32> {
    let mut args = std::env::args_os()
        .map(|arg| {
            arg.into_string()
                .map_err(|_arg| anyhow::anyhow!("invalid Bash argument"))
        })
        .collect::<Result<Vec<_>>>()?;
    script_driver::consume_background_wrapper_handshake(&mut args);
    rubash::invocation::materialize_command_file(&mut args);
    let arguments = args.get(1..).context("missing Bash invocation")?;
    match arguments.first().map(String::as_str) {
        Some("--version") => {
            rubash::usage::show_shell_version(None);
            return Ok(0);
        }
        Some("--help") => {
            rubash::usage::show_shell_help("bash", None);
            return Ok(0);
        }
        _ => {}
    }
    let invocation = match ShellInvocation::parse(arguments) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("bash: {error}");
            return Ok(2);
        }
    };
    let mut shell = if invocation.command.is_none() && invocation.script.is_none() {
        Shell::new_for_stdin_script()?
    } else {
        Shell::new_for_command()?
    };
    shell.no_rc = invocation.no_rc;
    shell.no_profile = invocation.no_profile;
    shell.rc_file = invocation.rc_file.as_ref().map(PathBuf::from);
    shell.no_editing = true;
    if let Err(error) = shell.apply_invocation_before_startup(&invocation) {
        eprintln!("bash: {error}");
        return Ok(2);
    }
    shell.session_mut().inherit_process_stdin();
    let startup_exit = if invocation.interactive {
        shell.run_interactive_startup_rc()
    } else {
        shell.source_non_interactive_env()
    };
    let code = if let Some(status) = startup_exit {
        status
    } else if let Some(command) = invocation.command {
        shell
            .session_mut()
            .variables()
            .set("BASH_EXECUTION_STRING", &command);
        shell.execute_script(&command)?
    } else if let Some(name) = invocation.script {
        shell.set_script_name(&name);
        let path = shell.session().resolve_shell_path(&name);
        let script = if path.exists() {
            path
        } else {
            shell.find_script_on_path(&name).unwrap_or(path)
        };
        match script_driver::read_script_bytes(&script) {
            Ok(source) => shell.execute_script(&source)?,
            Err(error) => {
                eprintln!("bash: {name}: {error}");
                if error.kind() == std::io::ErrorKind::NotFound {
                    127_i32
                } else {
                    126_i32
                }
            }
        }
    } else if invocation.interactive {
        shell.session_mut().run_interactive_stdin()?.status
    } else {
        shell.session_mut().run_stdin()?.status
    };
    Ok(shell.finish_with_engine_finish(code))
}
