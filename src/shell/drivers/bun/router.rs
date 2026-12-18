pub(super) const BOUNDARY: &str = r#"const prefix_@VAR_SUFFIX@ = `\x1b]9998;${process.env.FUNCTERM_MARKER};`;
const streamBoundary_@VAR_SUFFIX@ = (phase_@VAR_SUFFIX@, command_@VAR_SUFFIX@, completion_@VAR_SUFFIX@ = {}) => {
    const frame_@VAR_SUFFIX@ = Buffer.from(JSON.stringify({
        phase: phase_@VAR_SUFFIX@, id: command_@VAR_SUFFIX@.id, ...completion_@VAR_SUFFIX@
    })).toString("base64");
    const bytes_@VAR_SUFFIX@ = Buffer.from(`${prefix_@VAR_SUFFIX@}${frame_@VAR_SUFFIX@}\x07`);
    writeSync_@VAR_SUFFIX@(1, bytes_@VAR_SUFFIX@);
    writeSync_@VAR_SUFFIX@(2, bytes_@VAR_SUFFIX@);
};"#;
pub(super) const HOST: &str = r#"import { openSync, closeSync, appendFileSync, writeSync } from "node:fs";
import { join } from "node:path";
import { createConnection } from "node:net";
import { createInterface } from "node:readline";
const prefix = Buffer.from(`\x1b]9998;${process.env.FUNCTERM_MARKER};`);
const completions = new Map();
const commandRoot = join(process.env.FUNCTERM_SESSION_ROOT, "commands");
const socket = createConnection(process.env.FUNCTERM_CONTROL);
const lines = createInterface({ input: socket })[Symbol.asyncIterator]();
socket.write(`${process.env.FUNCTERM_KEY} ${process.env.FUNCTERM_FRAME_ID}\n`);
const exchange = async request => {
    socket.write(JSON.stringify(request) + "\n");
    const response = await lines.next();
    if (response.done) throw new Error("control channel closed");
    const { boundary, receipt } = JSON.parse(response.value);
    if (boundary) writeSync(1, boundary);
    return receipt;
};
let receipt;
const dispatch = async () => {
    receipt = await exchange({ action: "Claim" });
    if (process.platform === "win32") process.title = receipt.title;
    writeSync(1, receipt.start);
    child.send(receipt);
};
const ready = Promise.withResolvers();
const child = Bun.spawn({
    cmd: [process.execPath, process.argv[2]],
    stdin: "inherit", stdout: "pipe", stderr: "pipe",
    ipc(message) {
        if (message === "ready") ready.resolve();
        else ready.reject(new Error("unexpected shell message"));
    }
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
                if (frame.id !== receipt?.command_id) throw new Error("invalid stream command id");
                if (frame.phase === "start") {
                    if (active) throw new Error("stream command already active");
                    active = frame.id;
                    if (receipt.separate_output) output = openSync(join(commandRoot, active, name), "w");
                } else if (frame.phase === "end") {
                    if (active !== frame.id) throw new Error("stream completion does not match active command");
                    if (output !== undefined) closeSync(output);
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
                        await exchange({ action: "Finish", id: frame.id, code: frame.exitCode,
                            exit: frame.shellExit, elapsed: frame.elapsed, cwd: frame.cwd });
                        previous.release();
                        if (!frame.shellExit) dispatch().catch(fail);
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
function fail(error) {
    console.error(error);
    child.kill();
    process.exit(1);
}
ready.promise.then(() => exchange({ action: "Ready" })).then(dispatch).catch(fail);
try {
    await Promise.all([
        route(child.stdout, "stdout.txt", process.stdout),
        route(child.stderr, "stderr.txt", process.stderr),
    ]);
    process.exit(await child.exited);
} catch (error) {
    fail(error);
}
"#;
