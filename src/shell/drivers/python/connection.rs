pub(super) const SOURCE: &str = r#"import io as io_@VAR_SUFFIX@
import shutil as shutil_@VAR_SUFFIX@
def connect_@VAR_SUFFIX@():
    endpoint_@VAR_SUFFIX@ = os_@VAR_SUFFIX@.environ["FUNCTERM_CONTROL"]
    if os_@VAR_SUFFIX@.name == "nt":
        return open(endpoint_@VAR_SUFFIX@, "r+b", buffering=0)
    import socket as socket_@VAR_SUFFIX@
    client_@VAR_SUFFIX@ = socket_@VAR_SUFFIX@.socket(socket_@VAR_SUFFIX@.AF_UNIX)
    client_@VAR_SUFFIX@.connect(endpoint_@VAR_SUFFIX@)
    return client_@VAR_SUFFIX@.makefile("rwb", buffering=0)
channel_@VAR_SUFFIX@ = connect_@VAR_SUFFIX@()
reader_@VAR_SUFFIX@ = io_@VAR_SUFFIX@.BufferedReader(channel_@VAR_SUFFIX@)
writer_@VAR_SUFFIX@ = io_@VAR_SUFFIX@.BufferedWriter(channel_@VAR_SUFFIX@)
writer_@VAR_SUFFIX@.write((os_@VAR_SUFFIX@.environ["FUNCTERM_KEY"] + " " + os_@VAR_SUFFIX@.environ["FUNCTERM_FRAME_ID"] + "\n").encode())
def exchange_@VAR_SUFFIX@(**request_@VAR_SUFFIX@):
    writer_@VAR_SUFFIX@.write((json_@VAR_SUFFIX@.dumps(request_@VAR_SUFFIX@) + "\n").encode())
    writer_@VAR_SUFFIX@.flush()
    response_@VAR_SUFFIX@ = json_@VAR_SUFFIX@.loads(reader_@VAR_SUFFIX@.readline())
    emit_@VAR_SUFFIX@(response_@VAR_SUFFIX@["boundary"])
    return response_@VAR_SUFFIX@["receipt"]
def emit_@VAR_SUFFIX@(text_@VAR_SUFFIX@):
    sys_@VAR_SUFFIX@.stderr.flush()
    sys_@VAR_SUFFIX@.stdout.write(text_@VAR_SUFFIX@)
    sys_@VAR_SUFFIX@.stdout.flush()
"#;
