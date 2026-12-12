pub(super) const SCRIPT: &str = r#"class InteractiveConsole_@VAR_SUFFIX@(console_@VAR_SUFFIX@.InteractiveConsole):
    def runcode(self, code_@VAR_SUFFIX@):
        self.status_@VAR_SUFFIX@ = 0
        try:
            exec(code_@VAR_SUFFIX@, self.locals, self.locals)
        except SystemExit:
            raise
        except BaseException as error_@VAR_SUFFIX@:
            self.status_@VAR_SUFFIX@ = 130 if isinstance(error_@VAR_SUFFIX@, KeyboardInterrupt) else 1
            self.showtraceback()
    def execute(self, source_@VAR_SUFFIX@):
        try:
            flags_@VAR_SUFFIX@ = self.compile.compiler.flags | ast_@VAR_SUFFIX@.PyCF_ONLY_AST
            tree_@VAR_SUFFIX@ = compile(source_@VAR_SUFFIX@, "<console>", "exec", flags_@VAR_SUFFIX@, True)
            code_@VAR_SUFFIX@ = self.compile.compiler(
                ast_@VAR_SUFFIX@.Interactive(tree_@VAR_SUFFIX@.body), "<console>", "single"
            )
        except (SyntaxError, OverflowError, ValueError):
            self.showsyntaxerror()
            return 1
        self.runcode(code_@VAR_SUFFIX@)
        return self.status_@VAR_SUFFIX@
interpreter_@VAR_SUFFIX@ = InteractiveConsole_@VAR_SUFFIX@(globals())
"#;
