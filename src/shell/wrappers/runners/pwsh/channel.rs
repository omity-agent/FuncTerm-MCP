pub(super) const SOURCE: &str = r#"public sealed class FuncTermChannel {
    readonly StreamReader input;
    readonly StreamWriter output;
    public FuncTermChannel() {
        var path = Environment.GetEnvironmentVariable("FUNCTERM_CONTROL");
        Stream stream;
        if (OperatingSystem.IsWindows()) {
            var pipe = new System.IO.Pipes.NamedPipeClientStream(".", Path.GetFileName(path), System.IO.Pipes.PipeDirection.InOut);
            pipe.Connect();
            stream = pipe;
        } else {
            var socket = new System.Net.Sockets.Socket(System.Net.Sockets.AddressFamily.Unix, System.Net.Sockets.SocketType.Stream, System.Net.Sockets.ProtocolType.Unspecified);
            socket.Connect(new System.Net.Sockets.UnixDomainSocketEndPoint(path));
            stream = new System.Net.Sockets.NetworkStream(socket, true);
        }
        var encoding = new System.Text.UTF8Encoding(false, true);
        input = new StreamReader(stream, encoding);
        output = new StreamWriter(stream, encoding) { AutoFlush = true, NewLine = "\n" };
        output.WriteLine(Environment.GetEnvironmentVariable("FUNCTERM_KEY") + " " + Environment.GetEnvironmentVariable("FUNCTERM_FRAME_ID"));
    }
    public JsonElement Exchange(object request) {
        output.WriteLine(JsonSerializer.Serialize(request));
        using var response = JsonDocument.Parse(input.ReadLine() ?? throw new EndOfStreamException());
        var root = response.RootElement;
        Console.Write(root.GetProperty("boundary").GetString());
        return root.GetProperty("receipt").Clone();
    }
}"#;
