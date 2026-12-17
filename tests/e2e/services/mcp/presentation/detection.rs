extern crate alloc;
use super::{
    graphics_roundtrip::images,
    wire::{McpSession, result, text},
};
use alloc::rc::Rc;
use rmcp::serde_json::json;
#[test]
fn graphics_detection_agrees_with_the_pty_instead_of_the_parent_terminal() {
    let daemon = Rc::new(crate::support::locked_with_env(&[
        ("TERM", "screen-256color"),
        ("TERM_PROGRAM", "tmux"),
        ("TERM_PROGRAM_VERSION", "outer"),
        ("COLORTERM", "8bit"),
        ("TMUX", "outer"),
        ("KITTY_WINDOW_ID", "7"),
        ("LC_TERMINAL", "iTerm2"),
        ("WT_SESSION", "outer"),
    ]));
    let mut session = McpSession::on(&daemon, &["--no-profile"]);
    let created = session.call("new_tab", json!({"tabs":[{"starting_shell":"python"}]}));
    let tab = text(result(&created), "/tab_id");
    let source = r"import os, sys, time
env = os.environ
assert env['TERM'] == 'xterm-256color' and env['COLORTERM'] == 'truecolor'
assert env['TERM_PROGRAM'] == 'WezTerm'
assert not {'TMUX', 'KITTY_WINDOW_ID', 'LC_TERMINAL', 'WT_SESSION'}.intersection(env)
if sys.stdout.isatty():
    version = env['TERM_PROGRAM_VERSION']
    assert version and version != 'outer'
    if os.name == 'nt':
        import ctypes, msvcrt
        console = ctypes.windll.kernel32
        handle = console.GetStdHandle(-10)
        mode = ctypes.c_ulong()
        assert console.GetConsoleMode(handle, ctypes.byref(mode))
        assert console.SetConsoleMode(handle, (mode.value & ~6) | 512)
        def read():
            return msvcrt.getwch() if msvcrt.kbhit() else ''
    else:
        import select, termios, tty
        mode = termios.tcgetattr(0)
        tty.setraw(0)
        def read():
            return os.read(0, 1).decode() if select.select([0], [], [], 0)[0] else ''
    try:
        print('\x1b[>q\x1b_Gi=31,a=q,s=1,v=1,t=d,f=24;AAAA\x1b\\\x1b[c', end='', flush=True)
        reply = ''
        deadline = time.monotonic() + 3
        while time.monotonic() < deadline and not reply.endswith('c'):
            char = read()
            if not char:
                time.sleep(0.01)
            reply += char
    finally:
        if os.name == 'nt':
            assert console.SetConsoleMode(handle, mode.value)
        else:
            termios.tcsetattr(0, termios.TCSANOW, mode)
    assert f'\x1bP>|WezTerm {version}\x1b\\' in reply, repr(reply)
    assert '\x1b_Gi=31;OK\x1b\\' in reply, repr(reply)
    assert '4' in reply.split('\x1b[?')[-1].rstrip('c').split(';'), repr(reply)
print('\x1bPq#1;2;0;0;100#1~\x1b\\', flush=True)";
    for separate in [true, false] {
        let response = session.execute(tab, source, separate, 10.0);
        assert_eq!(images(&response).len(), 1, "{response}");
    }
}
