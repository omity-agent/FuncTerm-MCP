pub(super) const SCRIPT: &str = r#"const renderInput_@VAR_SUFFIX@ = server_@VAR_SUFFIX@.output.write.bind(server_@VAR_SUFFIX@.output);
server_@VAR_SUFFIX@.output = new Proxy(server_@VAR_SUFFIX@.output, {
    get(target_@VAR_SUFFIX@, property_@VAR_SUFFIX@) {
        const value_@VAR_SUFFIX@ = Reflect.get(target_@VAR_SUFFIX@, property_@VAR_SUFFIX@, target_@VAR_SUFFIX@);
        if (property_@VAR_SUFFIX@ !== "write") return typeof value_@VAR_SUFFIX@ === "function" ? value_@VAR_SUFFIX@.bind(target_@VAR_SUFFIX@) : value_@VAR_SUFFIX@;
        return (chunk_@VAR_SUFFIX@, ...args_@VAR_SUFFIX@) => {
            if (activeCommand_@VAR_SUFFIX@?.readingInput) {
                if (inputDepth_@VAR_SUFFIX@ === 0) return renderInput_@VAR_SUFFIX@(chunk_@VAR_SUFFIX@, ...args_@VAR_SUFFIX@);
                const callback_@VAR_SUFFIX@ = args_@VAR_SUFFIX@.at(-1);
                if (typeof callback_@VAR_SUFFIX@ === "function") callback_@VAR_SUFFIX@();
                return true;
            }
            return value_@VAR_SUFFIX@.call(target_@VAR_SUFFIX@, chunk_@VAR_SUFFIX@, ...args_@VAR_SUFFIX@);
        };
    }
});
const forwardInput_@VAR_SUFFIX@ = server_@VAR_SUFFIX@.write.bind(server_@VAR_SUFFIX@);
server_@VAR_SUFFIX@.write = (...args_@VAR_SUFFIX@) => {
    inputDepth_@VAR_SUFFIX@ += 1;
    if (activeCommand_@VAR_SUFFIX@) activeCommand_@VAR_SUFFIX@.readingInput = true;
    try {
        return forwardInput_@VAR_SUFFIX@(...args_@VAR_SUFFIX@);
    } finally {
        inputDepth_@VAR_SUFFIX@ -= 1;
    }
};
server_@VAR_SUFFIX@.prependListener("line", () => {
    if (activeCommand_@VAR_SUFFIX@) activeCommand_@VAR_SUFFIX@.readingInput = false;
});
server_@VAR_SUFFIX@.on("line", () => {
    if (activeCommand_@VAR_SUFFIX@) activeCommand_@VAR_SUFFIX@.readingInput = true;
});"#;
