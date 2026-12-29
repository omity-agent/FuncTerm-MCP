use crate::foundation::contract::{COMMAND_DIRECTORY_ENV, COMMAND_ID_ENV};
pub(super) fn source() -> String {
    format!(
        r#"public sealed class FuncTermNativeWrite : ArgumentTransformationAttribute {{
    public bool Written;
    public override object Transform(EngineIntrinsics engine, object value) {{
        Written = true;
        return value;
    }}
}}
public sealed class FuncTermSubmission {{
    const BindingFlags PrivateInstance = BindingFlags.Instance | BindingFlags.NonPublic;
    readonly Runspace runspace;
    readonly PSHost host;
    readonly EngineIntrinsics engine;
    readonly Dictionary<string,string> environment;
    readonly FuncTermChannel channel = new FuncTermChannel();
    bool ready;
    readonly MethodInfo runningPipeline, setHost, resetHost;
    readonly PropertyInfo availability;
    readonly Stopwatch timer = new Stopwatch();
    readonly FuncTermNativeWrite nativeWrite = new FuncTermNativeWrite();
    FuncTermOutputCapture capture;
    Pipeline execution;
    PSVariable nativeVariable;
    string commandId, directory, previousId, previousDirectory;
    bool separate, hostAttached, failed, createdNativeVariable;
    public FuncTermSubmission(Runspace runspace, PSHost host, EngineIntrinsics engine, string[] protectedNames) {{
        this.runspace = runspace;
        this.host = host;
        this.engine = engine;
        environment = protectedNames.ToDictionary(name => name, name => Environment.GetEnvironmentVariable(name));
        runningPipeline = runspace.GetType().GetMethod("GetCurrentlyRunningPipeline", PrivateInstance);
        setHost = host.GetType().GetMethod("SetHostRef", PrivateInstance);
        resetHost = host.GetType().GetMethod("RevertHostRef", PrivateInstance);
        availability = runspace.GetType().GetProperty("RunspaceAvailability");
        if (runningPipeline == null || setHost == null || resetHost == null || availability == null)
            throw new InvalidOperationException("PowerShell host does not expose submission lifecycle hooks");
        runspace.AvailabilityChanged += BeginExecution;
        EnsureShims();
    }}
    static void EnsureShims() {{
        var shim = Environment.GetEnvironmentVariable("FUNCTERM_SHIM_DIR");
        if (string.IsNullOrEmpty(shim)) throw new InvalidOperationException("Missing shell shim directory");
        var comparison = OperatingSystem.IsWindows() ? StringComparison.OrdinalIgnoreCase : StringComparison.Ordinal;
        var path = Environment.GetEnvironmentVariable("PATH") ?? "";
        var entries = path.Split(Path.PathSeparator).Where(entry => !string.Equals(entry, shim, comparison));
        Environment.SetEnvironmentVariable("PATH", string.Join(Path.PathSeparator, entries.Prepend(shim)));
    }}
    public string Accept() {{
        if (!ready) {{
            channel.Exchange(new {{ action = "Ready" }});
            ready = true;
        }}
        var receipt = channel.Exchange(new {{ action = "Claim" }});
        var id = receipt.GetProperty("command_id").GetString();
        var path = receipt.GetProperty("directory").GetString();
        var separateOutput = receipt.GetProperty("separate_output").GetBoolean();
        var source = receipt.GetProperty("source").GetString();
        commandId = id;
        directory = path;
        separate = separateOutput;
        hostAttached = failed = false;
        previousId = Environment.GetEnvironmentVariable("{COMMAND_ID_ENV}");
        previousDirectory = Environment.GetEnvironmentVariable("{COMMAND_DIRECTORY_ENV}");
        Environment.SetEnvironmentVariable("{COMMAND_ID_ENV}", id);
        Environment.SetEnvironmentVariable("{COMMAND_DIRECTORY_ENV}", path);
        EnsureShims();
        nativeVariable = engine.SessionState.PSVariable.Get("global:LASTEXITCODE");
        createdNativeVariable = nativeVariable == null;
        if (createdNativeVariable) {{
            engine.SessionState.PSVariable.Set("global:LASTEXITCODE", null);
            nativeVariable = engine.SessionState.PSVariable.Get("global:LASTEXITCODE");
        }}
        nativeVariable.Attributes.Add(nativeWrite);
        nativeWrite.Written = false;
        if (OperatingSystem.IsWindows()) Console.Title = receipt.GetProperty("title").GetString();
        Console.Write(receipt.GetProperty("start").GetString());
        timer.Restart();
        CurrentPipeline().StateChanged += ReleaseInput;
        if (string.IsNullOrWhiteSpace(source)) Complete(0, false);
        else engine.InvokeCommand.PreCommandLookupAction += ObservePrompt;
        return source;
    }}
    Pipeline CurrentPipeline() {{ return (Pipeline)runningPipeline.Invoke(runspace, null); }}
    static bool IsInteractive(Pipeline pipeline) {{
        return (bool)pipeline.GetType().GetProperty("AddToHistory", PrivateInstance).GetValue(pipeline);
    }}
    static bool HasEnded(PipelineState state) {{
        return state == PipelineState.Completed || state == PipelineState.Failed || state == PipelineState.Stopped;
    }}
    void ReleaseInput(object sender, PipelineStateEventArgs args) {{
        if (!HasEnded(args.PipelineStateInfo.State)) return;
        ((Pipeline)sender).StateChanged -= ReleaseInput;
        if (args.PipelineStateInfo.State == PipelineState.Completed &&
            CurrentPipeline() == null && runspace.RunspaceAvailability == RunspaceAvailability.Busy)
            availability.SetValue(runspace, RunspaceAvailability.Available);
    }}
    void BeginExecution(object sender, RunspaceAvailabilityEventArgs args) {{
        if (commandId == null || execution != null || args.RunspaceAvailability != RunspaceAvailability.Busy) return;
        try {{
            var pipeline = CurrentPipeline();
            if (pipeline == null || pipeline.Commands.Count == 0 || !IsInteractive(pipeline)) return;
            execution = pipeline;
            if (separate) {{
                capture = new FuncTermOutputCapture(directory);
                if (!OperatingSystem.IsWindows()) pipeline.StateChanged += RestoreConsole;
                FuncTermConsoleHost.Separate(pipeline);
            }}
            setHost.Invoke(host, new object[] {{ new FuncTermConsoleHost(host, separate, Exit) }});
            hostAttached = true;
        }} catch (Exception error) {{
            failed = true;
            ReportFailure("prepare", error);
        }}
    }}
    void RestoreConsole(object sender, PipelineStateEventArgs args) {{
        if (!HasEnded(args.PipelineStateInfo.State)) return;
        ((Pipeline)sender).StateChanged -= RestoreConsole;
        try {{ capture?.Dispose(); }}
        catch (Exception error) {{ AbortCompletion(error); }}
    }}
    void ObservePrompt(object sender, CommandLookupEventArgs args) {{
        if (args.CommandName != "prompt" || (execution != null && !HasEnded(execution.PipelineStateInfo.State))) return;
        try {{
            var pipeline = CurrentPipeline();
            if (pipeline != null && pipeline.Commands.Count == 1 &&
                pipeline.Commands[0].CommandText == "prompt" && !IsInteractive(pipeline))
                Complete(null, false);
        }} catch (Exception error) {{
            AbortCompletion(error);
        }}
    }}
    static void ReportFailure(string action, Exception error) {{
        Console.Error.WriteLine("FuncTerm could not " + action + " the PowerShell submission.");
        if ((Environment.GetEnvironmentVariable("FUNCTERM_DIAGNOSTICS_FILTER") ?? "").Contains("debug"))
            Console.Error.WriteLine(error);
    }}
    static void AbortCompletion(Exception error) {{
        try {{ ReportFailure("complete", error); }}
        finally {{ Environment.Exit(1); }}
    }}
    void Exit(int code) {{ Complete(code, true); }}
    void Complete(int? explicitCode, bool sessionExit) {{
        if (commandId == null) return;
        engine.InvokeCommand.PreCommandLookupAction -= ObservePrompt;
        try {{
            PublishCompletion(explicitCode, sessionExit);
        }} catch (Exception error) {{
            AbortCompletion(error);
        }}
    }}
    void PublishCompletion(int? explicitCode, bool sessionExit) {{
        timer.Stop();
        var state = execution?.PipelineStateInfo.State;
        var succeeded = !failed && state != PipelineState.Failed &&
            LanguagePrimitives.IsTrue(engine.SessionState.PSVariable.GetValue("?"));
        var nativeCode = nativeVariable.Value;
        var exitCode = explicitCode ?? (state == PipelineState.Stopped ? 130 : succeeded ? 0 :
            nativeWrite.Written && nativeCode != null && LanguagePrimitives.ConvertTo<int>(nativeCode) != 0
                ? LanguagePrimitives.ConvertTo<int>(nativeCode) : 1);
        nativeVariable.Attributes.Remove(nativeWrite);
        if (createdNativeVariable && !nativeWrite.Written) engine.SessionState.PSVariable.Remove("global:LASTEXITCODE");
        if (hostAttached) resetHost.Invoke(host, null);
        if (capture != null) {{
            capture.Dispose();
            Console.Write(File.ReadAllText(capture.Stdout));
            Console.Error.Write(File.ReadAllText(capture.Stderr));
            capture = null;
        }}
        foreach (var pair in environment) Environment.SetEnvironmentVariable(pair.Key, pair.Value);
        EnsureShims();
        var elapsed = timer.Elapsed.TotalMilliseconds.ToString(CultureInfo.InvariantCulture) + "ms";
        channel.Exchange(new {{ action = "Finish", id = commandId, code = exitCode, elapsed,
            cwd = engine.SessionState.Path.CurrentFileSystemLocation.ProviderPath, exit = sessionExit }});
        Environment.SetEnvironmentVariable("{COMMAND_ID_ENV}", previousId);
        Environment.SetEnvironmentVariable("{COMMAND_DIRECTORY_ENV}", previousDirectory);
        commandId = null;
        execution = null;
    }}
}}
"#
    )
}
