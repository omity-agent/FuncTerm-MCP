pub(super) const BOUNDARY: &str = r#"const streamBoundary_@VAR_SUFFIX@ = (phase_@VAR_SUFFIX@, command_@VAR_SUFFIX@, completion_@VAR_SUFFIX@ = {}) => {
    const frame_@VAR_SUFFIX@ = Buffer.from(JSON.stringify({
        phase: phase_@VAR_SUFFIX@, id: command_@VAR_SUFFIX@.id, ...completion_@VAR_SUFFIX@
    })).toString("base64");
    const bytes_@VAR_SUFFIX@ = Buffer.from(`\x1b]9998;FuncTerm;${frame_@VAR_SUFFIX@}\x07`);
    writeSync_@VAR_SUFFIX@(1, bytes_@VAR_SUFFIX@);
    writeSync_@VAR_SUFFIX@(2, bytes_@VAR_SUFFIX@);
};"#;
pub(super) const HOST: &str = r#"import { openSync, closeSync, appendFileSync, writeSync } from "node:fs";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
const prefix = Buffer.from("\x1b]9998;FuncTerm;");
const completions = new Map();
const helper = process.env.FUNCTERM_HELPER_EXECUTABLE;
const commandRoot = join(process.env.FUNCTERM_SESSION_ROOT, "commands");
const child = Bun.spawn({
    cmd: [process.execPath, process.argv[2]],
    stdin: "inherit", stdout: "pipe", stderr: "pipe",
});
const route = async (stream, name, terminal) => {
    let pending = Buffer.alloc(0), output, active;
    const emit = bytes => {
        if (!bytes.length) return;
        if (output !== undefined) appendFileSync(output, bytes);
        let offset = 0;
        while (offset < bytes.length) {
            const written = writeSync(terminal.fd, bytes, offset, bytes.length - offset);
            if (written === 0) throw new Error("terminal output write made no progress");
            offset += written;
        }
    };
    try {
        for await (const chunk of stream) {
            pending = Buffer.concat([pending, Buffer.from(chunk)]);
            while (pending.length) {
                const start = pending.indexOf(prefix);
                if (start < 0) {
                    let retained = Math.min(prefix.length - 1, pending.length);
                    while (retained && !pending.subarray(-retained).equals(prefix.subarray(0, retained))) retained--;
                    emit(pending.subarray(0, pending.length - retained));
                    pending = pending.subarray(pending.length - retained);
                    break;
                }
                emit(pending.subarray(0, start));
                pending = pending.subarray(start);
                const end = pending.indexOf(7, prefix.length);
                if (end < 0) {
                    if (pending.length > 65536) throw new Error("oversized stream boundary");
                    break;
                }
                const frame = JSON.parse(Buffer.from(pending.subarray(prefix.length, end).toString(), "base64").toString());
                pending = pending.subarray(end + 1);
                if (!/^command-[a-z0-9]+$/.test(frame.id)) throw new Error("invalid stream command id");
                if (frame.phase === "start") {
                    if (active) throw new Error("stream command already active");
                    active = frame.id;
                    output = openSync(join(commandRoot, active, name), "w");
                } else if (frame.phase === "end") {
                    if (active !== frame.id) throw new Error("stream completion does not match active command");
                    closeSync(output);
                    output = undefined;
                    active = undefined;
                    const previous = completions.get(frame.id);
                    if (!previous) {
                        let release;
                        const completed = new Promise(resolve => { release = resolve; });
                        completions.set(frame.id, { name, release });
                        await completed;
                    } else {
                        if (previous.name === name) throw new Error("duplicate stream completion");
                        completions.delete(frame.id);
                        const result = spawnSync(helper, [
                            "internal-write-done", "--command-id", frame.id,
                            "--directory", join(commandRoot, frame.id),
                            "--exit-code", String(frame.exitCode),
                            "--session-exit", String(frame.shellExit),
                            "--time-consumption", frame.elapsed, "--cwd", frame.cwd,
                        ], { stdio: "inherit" });
                        if (result.error) throw result.error;
                        if (result.status !== 0) throw new Error(`stream completion helper exited with ${result.status}`);
                        previous.release();
                    }
                } else {
                    throw new Error("unknown stream boundary phase");
                }
            }
        }
        emit(pending);
        if (completions.size) throw new Error("stream ended before command boundary completed");
    } finally {
        if (output !== undefined) closeSync(output);
    }
};
try {
    await Promise.all([
        route(child.stdout, "stdout.txt", process.stdout),
        route(child.stderr, "stderr.txt", process.stderr),
    ]);
    process.exit(await child.exited);
} catch (error) {
    console.error(error);
    child.kill();
    process.exit(1);
}
"#;
