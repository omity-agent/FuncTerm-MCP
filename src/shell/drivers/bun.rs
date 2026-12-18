use super::{DriverStartup, StartupContext};
use anyhow::{Context as _, Result};
use std::path::Path;
pub(super) fn startup(context: StartupContext<'_>) -> Result<DriverStartup> {
    let script = context.startup_directory.join("repl-bootstrap.ts");
    fs_err::write(&script, script_source(&json_path(context.cwd)?))?;
    let host = context.startup_directory.join("stream-router.ts");
    fs_err::write(&host, router::HOST)?;
    Ok(DriverStartup {
        args: vec![
            crate::foundation::filesystem::path_text(&host, "Bun stream router path")?,
            crate::foundation::filesystem::path_text(&script, "Bun REPL bootstrap path")?,
        ],
        env: Vec::new(),
    })
}
pub(super) fn interactive_arguments(arguments: &[std::ffi::OsString]) -> bool {
    matches!(arguments, [argument] if argument == "repl" || argument == "--interactive")
}
fn json_path(path: &Path) -> Result<String> {
    sonic_rs::to_string(&crate::foundation::filesystem::path_text(
        path,
        "Bun bootstrap path",
    )?)
    .context("failed to encode Bun bootstrap path")
}
mod echo_control;
mod router;
use crate::foundation::contract::{COMMAND_DIRECTORY_ENV, COMMAND_ID_ENV};
fn script_source(cwd: &str) -> String {
    let protected = crate::shell::wrappers::quoted_protected_environment_names();
    let bootstrap = format!(
        r#"import {{ writeSync as writeSync_@VAR_SUFFIX@ }} from "node:fs";
        import {{ delimiter as delimiter_@VAR_SUFFIX@ }} from "node:path";
	import {{ Recoverable as Recoverable_@VAR_SUFFIX@, start as start_@VAR_SUFFIX@ }} from "node:repl";
	import {{ inspect as inspect_@VAR_SUFFIX@ }} from "node:util";
	process.chdir({cwd});
	process.env.FUNCTERM_CURRENT_SHELL = "bun";
		const server_@VAR_SUFFIX@ = start_@VAR_SUFFIX@({{ prompt: "> " }});
		server_@VAR_SUFFIX@.context.console = console;
	const evaluate_@VAR_SUFFIX@ = server_@VAR_SUFFIX@.eval;
	let activeCommand_@VAR_SUFFIX@;
	let dispatching_@VAR_SUFFIX@ = false;
	let inputDepth_@VAR_SUFFIX@ = 0;
	let pendingEvaluations_@VAR_SUFFIX@ = 0;
		let deferredPrompt_@VAR_SUFFIX@;
		let evaluationReturned_@VAR_SUFFIX@ = false;
			{echo_control}
        const prependShimPath_@VAR_SUFFIX@ = () => {{
	    const shim_@VAR_SUFFIX@ = process.env.FUNCTERM_SHIM_DIR;
	    if (!shim_@VAR_SUFFIX@) return;
	    process.env.PATH = [shim_@VAR_SUFFIX@, ...(process.env.PATH ?? "").split(delimiter_@VAR_SUFFIX@).filter(value_@VAR_SUFFIX@ => value_@VAR_SUFFIX@ && value_@VAR_SUFFIX@ !== shim_@VAR_SUFFIX@)].join(delimiter_@VAR_SUFFIX@);
	}};
	{output_capture}
	const restoreEnvironment_@VAR_SUFFIX@ = (name_@VAR_SUFFIX@, value_@VAR_SUFFIX@) => value_@VAR_SUFFIX@ === undefined ? delete process.env[name_@VAR_SUFFIX@] : process.env[name_@VAR_SUFFIX@] = value_@VAR_SUFFIX@;
		const finishCommand_@VAR_SUFFIX@ = (exitCode_@VAR_SUFFIX@ = undefined) => {{
	    const command_@VAR_SUFFIX@ = activeCommand_@VAR_SUFFIX@;
		    if (!command_@VAR_SUFFIX@) return;
		    activeCommand_@VAR_SUFFIX@ = undefined;
	    server_@VAR_SUFFIX@.writer = command_@VAR_SUFFIX@.previousWriter;
	    const elapsed_@VAR_SUFFIX@ = `${{Math.max(1, Math.ceil(performance.now() - command_@VAR_SUFFIX@.started))}}ms`;
            Object.assign(process.env, command_@VAR_SUFFIX@.protectedEnvironment);
		    prependShimPath_@VAR_SUFFIX@();
                            streamBoundary_@VAR_SUFFIX@("end", command_@VAR_SUFFIX@, {{ exitCode: exitCode_@VAR_SUFFIX@ ?? (command_@VAR_SUFFIX@.failed ? 1 : 0), shellExit: exitCode_@VAR_SUFFIX@ !== undefined, elapsed: elapsed_@VAR_SUFFIX@, cwd: process.cwd() }});
	    restoreEnvironment_@VAR_SUFFIX@("{command_id_env}", command_@VAR_SUFFIX@.previousId);
	    restoreEnvironment_@VAR_SUFFIX@("{command_directory_env}", command_@VAR_SUFFIX@.previousDirectory);
	}};
	const displayPrompt_@VAR_SUFFIX@ = server_@VAR_SUFFIX@.displayPrompt.bind(server_@VAR_SUFFIX@);
	server_@VAR_SUFFIX@.displayPrompt = (...args_@VAR_SUFFIX@) => {{
	    const nativeError_@VAR_SUFFIX@ = activeCommand_@VAR_SUFFIX@ && server_@VAR_SUFFIX@.context._error !== activeCommand_@VAR_SUFFIX@.previousError;
	    if (nativeError_@VAR_SUFFIX@) {{
	        activeCommand_@VAR_SUFFIX@.failed = true;
	        pendingEvaluations_@VAR_SUFFIX@ = 0;
	        evaluationReturned_@VAR_SUFFIX@ = true;
	    }}
	    if (activeCommand_@VAR_SUFFIX@ && (inputDepth_@VAR_SUFFIX@ > 0 || pendingEvaluations_@VAR_SUFFIX@ > 0 || !evaluationReturned_@VAR_SUFFIX@)) {{
	        deferredPrompt_@VAR_SUFFIX@ = args_@VAR_SUFFIX@;
	        return;
	    }}
	    finishCommand_@VAR_SUFFIX@();
	    return displayPrompt_@VAR_SUFFIX@(...args_@VAR_SUFFIX@);
	}};
	const finishDeferredPrompt_@VAR_SUFFIX@ = () => {{
	    if (!activeCommand_@VAR_SUFFIX@ || inputDepth_@VAR_SUFFIX@ > 0 || pendingEvaluations_@VAR_SUFFIX@ > 0 || !evaluationReturned_@VAR_SUFFIX@ || !deferredPrompt_@VAR_SUFFIX@) return;
	    const args_@VAR_SUFFIX@ = deferredPrompt_@VAR_SUFFIX@;
	    deferredPrompt_@VAR_SUFFIX@ = undefined;
	    finishCommand_@VAR_SUFFIX@();
	    displayPrompt_@VAR_SUFFIX@(...args_@VAR_SUFFIX@);
	}};
	server_@VAR_SUFFIX@.eval = (source_@VAR_SUFFIX@, context_@VAR_SUFFIX@, file_@VAR_SUFFIX@, callback_@VAR_SUFFIX@) => {{
	    if (activeCommand_@VAR_SUFFIX@) activeCommand_@VAR_SUFFIX@.readingInput = false;
	    pendingEvaluations_@VAR_SUFFIX@ += 1;
	    let callbackCalled_@VAR_SUFFIX@ = false;
		    const finishEvaluation_@VAR_SUFFIX@ = (error_@VAR_SUFFIX@, value_@VAR_SUFFIX@) => {{
		        if (callbackCalled_@VAR_SUFFIX@) return;
		        callbackCalled_@VAR_SUFFIX@ = true;
		        if (activeCommand_@VAR_SUFFIX@) activeCommand_@VAR_SUFFIX@.readingInput = false;
	        if (activeCommand_@VAR_SUFFIX@ && error_@VAR_SUFFIX@ instanceof Recoverable_@VAR_SUFFIX@ && inputDepth_@VAR_SUFFIX@ > 0) {{
	            activeCommand_@VAR_SUFFIX@.readingInput = true;
	        }} else if (activeCommand_@VAR_SUFFIX@ && error_@VAR_SUFFIX@) {{
	            activeCommand_@VAR_SUFFIX@.failed = true;
	        }}
	        pendingEvaluations_@VAR_SUFFIX@ -= 1;
	        callback_@VAR_SUFFIX@(error_@VAR_SUFFIX@, value_@VAR_SUFFIX@);
	        if (activeCommand_@VAR_SUFFIX@ && inputDepth_@VAR_SUFFIX@ > 0) activeCommand_@VAR_SUFFIX@.readingInput = true;
	        finishDeferredPrompt_@VAR_SUFFIX@();
	    }};
	    try {{
	        const returned_@VAR_SUFFIX@ = evaluate_@VAR_SUFFIX@.call(server_@VAR_SUFFIX@, source_@VAR_SUFFIX@, context_@VAR_SUFFIX@, file_@VAR_SUFFIX@, finishEvaluation_@VAR_SUFFIX@);
	        if (returned_@VAR_SUFFIX@ && typeof returned_@VAR_SUFFIX@.then === "function") {{
	            returned_@VAR_SUFFIX@.then(value_@VAR_SUFFIX@ => finishEvaluation_@VAR_SUFFIX@(null, value_@VAR_SUFFIX@), error_@VAR_SUFFIX@ => finishEvaluation_@VAR_SUFFIX@(error_@VAR_SUFFIX@));
	        }}
	    }} finally {{
	        evaluationReturned_@VAR_SUFFIX@ = true;
	        finishDeferredPrompt_@VAR_SUFFIX@();
	    }}
	}};
		server_@VAR_SUFFIX@.on("exit", () => process.exit(0));
        process.on("exit", exitCode_@VAR_SUFFIX@ => finishCommand_@VAR_SUFFIX@(exitCode_@VAR_SUFFIX@));
        const dispatch_@VAR_SUFFIX@ = (receipt_@VAR_SUFFIX@) => {{
	    if (dispatching_@VAR_SUFFIX@ || activeCommand_@VAR_SUFFIX@) return;
	    dispatching_@VAR_SUFFIX@ = true;
	    try {{
		        const commandId_@VAR_SUFFIX@ = receipt_@VAR_SUFFIX@.command_id;
		        const directory_@VAR_SUFFIX@ = receipt_@VAR_SUFFIX@.directory;
                const source_@VAR_SUFFIX@ = receipt_@VAR_SUFFIX@.source;
		        const workingDirectory_@VAR_SUFFIX@ = receipt_@VAR_SUFFIX@.working_directory;
	        const previousId_@VAR_SUFFIX@ = process.env.{command_id_env};
	        const previousDirectory_@VAR_SUFFIX@ = process.env.{command_directory_env};
                const protectedEnvironment_@VAR_SUFFIX@ = Object.fromEntries(
                    Object.entries(process.env).filter(([name_@VAR_SUFFIX@]) => [{protected}].includes(name_@VAR_SUFFIX@.toUpperCase()))
                );
	        const previousError_@VAR_SUFFIX@ = server_@VAR_SUFFIX@.context._error;
	        process.env.{command_id_env} = commandId_@VAR_SUFFIX@;
	        process.env.{command_directory_env} = directory_@VAR_SUFFIX@;
	        prependShimPath_@VAR_SUFFIX@();
	        process.chdir(workingDirectory_@VAR_SUFFIX@);
	        const previousWriter_@VAR_SUFFIX@ = server_@VAR_SUFFIX@.writer;
	        if (receipt_@VAR_SUFFIX@.separate_output) server_@VAR_SUFFIX@.writer = value_@VAR_SUFFIX@ => inspect_@VAR_SUFFIX@(value_@VAR_SUFFIX@, {{ ...previousWriter_@VAR_SUFFIX@.options, colors: false }});
	        activeCommand_@VAR_SUFFIX@ = {{
				id: commandId_@VAR_SUFFIX@, directory: directory_@VAR_SUFFIX@, output: directory_@VAR_SUFFIX@,
	            previousId: previousId_@VAR_SUFFIX@, previousDirectory: previousDirectory_@VAR_SUFFIX@,
	            protectedEnvironment: protectedEnvironment_@VAR_SUFFIX@,
	            previousError: previousError_@VAR_SUFFIX@, previousWriter: previousWriter_@VAR_SUFFIX@,
		            started: performance.now(), failed: false, readingInput: true,
			        }};
			        streamBoundary_@VAR_SUFFIX@("start", activeCommand_@VAR_SUFFIX@);
		        evaluationReturned_@VAR_SUFFIX@ = true;
                    inputDepth_@VAR_SUFFIX@ += 1;
                    try {{
                        server_@VAR_SUFFIX@.emit("line", source_@VAR_SUFFIX@);
                    }} finally {{
                        inputDepth_@VAR_SUFFIX@ -= 1;
                    }}
	        finishDeferredPrompt_@VAR_SUFFIX@();
	        server_@VAR_SUFFIX@.resume();
	    }} catch (error_@VAR_SUFFIX@) {{
	        console.error(error_@VAR_SUFFIX@);
	        server_@VAR_SUFFIX@.close();
	    }} finally {{
	        dispatching_@VAR_SUFFIX@ = false;
	    }}
	}};
	server_@VAR_SUFFIX@.resume();
        process.on("message", dispatch_@VAR_SUFFIX@);
        process.send("ready");"#,
        command_id_env = COMMAND_ID_ENV,
        command_directory_env = COMMAND_DIRECTORY_ENV,
        output_capture = router::BOUNDARY,
        echo_control = echo_control::SCRIPT,
    );
    crate::shell::wrappers::VariableNamespace::new().render(&bootstrap)
}
