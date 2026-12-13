mod echo_control;
mod transport;
use crate::foundation::contract::{
    COMMAND_DIRECTORY_ENV, COMMAND_FILE, COMMAND_ID_ENV, DISPATCH_FILE, HELPER_EXECUTABLE_ENV,
};
pub(super) const fn host_script() -> &'static str {
    transport::HOST
}
pub(super) fn script(cwd: &str, ready: &str) -> String {
    let protected = crate::shell::wrappers::quoted_protected_environment_names();
    let bootstrap = format!(
        r#"import {{ spawnSync as spawnSync_@VAR_SUFFIX@ }} from "node:child_process";
			import {{ existsSync as existsSync_@VAR_SUFFIX@, readFileSync as readFileSync_@VAR_SUFFIX@, watch as watch_@VAR_SUFFIX@, writeFileSync as writeFileSync_@VAR_SUFFIX@, writeSync as writeSync_@VAR_SUFFIX@ }} from "node:fs";
	import {{ join as join_@VAR_SUFFIX@, delimiter as delimiter_@VAR_SUFFIX@ }} from "node:path";
	import {{ Recoverable as Recoverable_@VAR_SUFFIX@, start as start_@VAR_SUFFIX@ }} from "node:repl";
	import {{ format as format_@VAR_SUFFIX@, inspect as inspect_@VAR_SUFFIX@ }} from "node:util";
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
		const runHelper_@VAR_SUFFIX@ = (args_@VAR_SUFFIX@, capture_@VAR_SUFFIX@ = false) => {{
	    const helper_@VAR_SUFFIX@ = process.env.{helper_env};
	    if (!helper_@VAR_SUFFIX@) throw new Error("{helper_env} is not set");
		    const result_@VAR_SUFFIX@ = spawnSync_@VAR_SUFFIX@(helper_@VAR_SUFFIX@, args_@VAR_SUFFIX@, {{ env: process.env, stdio: capture_@VAR_SUFFIX@ ? "pipe" : "inherit", encoding: "utf8" }});
	    if (result_@VAR_SUFFIX@.error) throw result_@VAR_SUFFIX@.error;
		    if (result_@VAR_SUFFIX@.status !== 0) throw new Error(`FuncTerm helper exited with ${{result_@VAR_SUFFIX@.status}}: ${{result_@VAR_SUFFIX@.stderr ?? ""}}`);
		    return result_@VAR_SUFFIX@.stdout;
	}};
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
		server_@VAR_SUFFIX@.on("exit", () => {{
		    watcher_@VAR_SUFFIX@.close();
		}});
		process.on("exit", exitCode_@VAR_SUFFIX@ => finishCommand_@VAR_SUFFIX@(exitCode_@VAR_SUFFIX@));
        const stateDirectory_@VAR_SUFFIX@ = process.env.FUNCTERM_FRAME_STATE;
	const dispatchFile_@VAR_SUFFIX@ = join_@VAR_SUFFIX@(stateDirectory_@VAR_SUFFIX@, "{dispatch_file}");
	const dispatch_@VAR_SUFFIX@ = () => {{
	    if (dispatching_@VAR_SUFFIX@ || activeCommand_@VAR_SUFFIX@) return;
	    dispatching_@VAR_SUFFIX@ = true;
	    try {{
		        const receipt_@VAR_SUFFIX@ = JSON.parse(runHelper_@VAR_SUFFIX@(["internal-claim-command", "--session-root", process.env.FUNCTERM_SESSION_ROOT, "--shell", "bun"], true));
		        const commandId_@VAR_SUFFIX@ = receipt_@VAR_SUFFIX@.command_id;
		        const directory_@VAR_SUFFIX@ = receipt_@VAR_SUFFIX@.directory;
                const source_@VAR_SUFFIX@ = readFileSync_@VAR_SUFFIX@(join_@VAR_SUFFIX@(directory_@VAR_SUFFIX@, "{command_file}"), "utf8");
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
	        runHelper_@VAR_SUFFIX@(["internal-write-start", "--command-id", commandId_@VAR_SUFFIX@, "--directory", directory_@VAR_SUFFIX@]);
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
	const watcher_@VAR_SUFFIX@ = watch_@VAR_SUFFIX@(stateDirectory_@VAR_SUFFIX@, () => {{
	    if (!existsSync_@VAR_SUFFIX@(dispatchFile_@VAR_SUFFIX@)) return;
	    try {{
	        dispatch_@VAR_SUFFIX@();
	    }} catch (error_@VAR_SUFFIX@) {{
	        console.error(error_@VAR_SUFFIX@);
	        server_@VAR_SUFFIX@.close();
	    }}
	}});
	server_@VAR_SUFFIX@.resume();
	writeFileSync_@VAR_SUFFIX@({ready}, "");
"#,
        helper_env = HELPER_EXECUTABLE_ENV,
        dispatch_file = DISPATCH_FILE,
        command_file = COMMAND_FILE,
        command_id_env = COMMAND_ID_ENV,
        command_directory_env = COMMAND_DIRECTORY_ENV,
        output_capture = transport::BOUNDARY,
        echo_control = echo_control::SCRIPT,
    );
    crate::shell::wrappers::VariableNamespace::new().render(&bootstrap)
}
