use super::redirection;
use crate::foundation::filesystem::path_text;
use crate::runtime::bridge::{Channel, Receipt, Request, emit, replay_streams};
use crate::shell::shims;
use anyhow::{Result, ensure};
use niubash_runtime::Shell;
use rubash::api::Session;
use std::path::Path;
use std::time::Instant;
pub(super) fn serve() -> Result<i32> {
    let mut control = Channel::connect()?;
    let baseline = niubash_runtime::console_guard::capture();
    let protected = shims::PROTECTED_ENVIRONMENT_NAMES
        .into_iter()
        .map(|name| {
            let value = match std::env::var(name) {
                Ok(text) => Some(text),
                Err(std::env::VarError::NotPresent) => None,
                Err(error) => return Err(error),
            };
            Ok((name, value))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let shim = Session::shell_pwd_display_path(&std::env::var(shims::SHIM_DIR_ENV)?);
    let profile = super::super::routing::load_profile(&[])?;
    let plain = super::super::routing::ignore_shell_style()?;
    let mut shell = Shell::new()?;
    shell.no_rc = !profile;
    shell.no_profile = !profile;
    shell.no_editing = true;
    shell.set_script_name("bash");
    shell.session_mut().inherit_process_stdin();
    shell.enter_interactive();
    let console_read =
        CONSOLE_READ.replace("@SUFFIX@", &crate::foundation::contract::random_suffix());
    ensure!(
        shell.execute_script(&console_read)? == 0_i32,
        "cannot enable Bash console editing"
    );
    if let Some(status) = shell.run_interactive_startup_rc() {
        return Ok(shell.finish_with_engine_finish(status));
    }
    shell.execute_script("builtin set +o history\nbuiltin unset HISTFILE")?;
    if plain {
        shell.execute_script("builtin unset PROMPT_COMMAND\nPS1='> '\nPS2='> '")?;
    }
    shell.session_mut().set_last_status(0);
    control.boundary(&Request::Ready)?;
    loop {
        let template = shell
            .session()
            .variable_value("PS1")
            .unwrap_or_else(|| "$ ".to_owned());
        emit(false, &shell.session_mut().expand_prompt(&template))?;
        niubash_runtime::console_guard::prepare_foreground_command(&baseline);
        let receipt = control.claim()?;
        let session = shell.session_mut();
        let cwd = Path::new(&receipt.working_directory);
        if session.cwd() != cwd {
            ensure!(session.set_cwd(cwd), "unable to enter working directory");
        }
        for entry in &protected {
            let name = entry.0;
            if let Some(text) = entry.1.as_deref() {
                export(session, name, text);
            } else if session.variable_value(name).is_some() {
                ensure!(
                    session.variables().unset(name),
                    "could not restore Bash environment"
                );
            }
        }
        export(session, shims::COMMAND_ID_ENV, &receipt.command_id);
        export(session, shims::COMMAND_DIRECTORY_ENV, &receipt.directory);
        let path = session.variable_value(shims::PATH_ENV).unwrap_or_default();
        let managed = if path.is_empty() {
            shim.clone()
        } else if path == shim
            || path
                .strip_prefix(&shim)
                .is_some_and(|tail| tail.starts_with([':', ';']))
        {
            path
        } else {
            format!("{shim}:{path}")
        };
        export(session, shims::PATH_ENV, &managed);
        if let Some(code) = submit(&mut shell, &mut control, receipt)? {
            return Ok(code);
        }
    }
}
fn export(session: &mut Session, name: &str, value: &str) {
    let mut variables = session.variables();
    variables.set(name, value);
    variables.set_exported(name, true);
}
fn submit(shell: &mut Shell, control: &mut Channel, receipt: Receipt) -> Result<Option<i32>> {
    emit(false, &receipt.start)?;
    let directory = Path::new(&receipt.directory);
    let started = Instant::now();
    let mut execute = || {
        let _watch = niubash_runtime::ctrl_c::ForegroundWatch::arm();
        let status = shell.execute_interactive_script(&receipt.source)?;
        let exit = shell.take_session_exit_jump();
        let code = exit.map_or(status, |value| shell.finish_with_engine_finish(value));
        Ok((code, exit.is_some()))
    };
    let (code, exit) = if receipt.separate_output {
        redirection::capture(directory, execute)?
    } else {
        execute()?
    };
    let elapsed = started.elapsed();
    if receipt.separate_output {
        replay_streams(directory, false)?;
    }
    control.boundary(&Request::Finish {
        id: receipt.command_id,
        code,
        cwd: path_text(shell.session().cwd(), "Bash working directory")?,
        exit,
        elapsed: Some(humantime::format_duration(elapsed).to_string()),
    })?;
    Ok(exit.then_some(code))
}
const CONSOLE_READ: &str = r#"read() {
    if [[ -t 0 && -c /dev/stdin && ! -v TMOUT ]] && ! builtin read -t 0; then
        local option_@SUFFIX@
        for option_@SUFFIX@ in "$@"; do
            case "$option_@SUFFIX@" in
                --) break ;;
                -*[tNu]*) builtin read "$@"; return $? ;;
            esac
        done
        builtin read -e "$@"
    else
        builtin read "$@"
    fi
}"#;
