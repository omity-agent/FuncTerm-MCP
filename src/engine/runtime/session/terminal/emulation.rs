use crate::foundation::environment::environment_name_equals;
use alloc::sync::Arc;
use anyhow::{Result, bail};
use core::sync::atomic::{AtomicUsize, Ordering};
use parking_lot::Mutex;
use portable_pty::PtySize;
use std::ffi::OsString;
use std::io::{self, Write};
use wezterm_term::{Alert, AlertHandler, TerminalConfiguration, TerminalSize, color::ColorPalette};
const PROGRAM: &str = "WezTerm";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const ENVIRONMENT: [(&str, &str); 4] = [
    ("TERM", "xterm-256color"),
    ("COLORTERM", "truecolor"),
    ("TERM_PROGRAM", PROGRAM),
    ("TERM_PROGRAM_VERSION", VERSION),
];
const OUTER_TERMINAL: &[&str] = &[
    "GHOSTTY_BIN_DIR",
    "GHOSTTY_RESOURCES_DIR",
    "ITERM_SESSION_ID",
    "KITTY_PID",
    "KITTY_WINDOW_ID",
    "KONSOLE_VERSION",
    "LC_TERMINAL",
    "LC_TERMINAL_VERSION",
    "STY",
    "TMUX",
    "TMUX_PANE",
    "VTE_VERSION",
    "WT_SESSION",
    "XTERM_VERSION",
    "ZELLIJ",
    "ZELLIJ_SESSION_NAME",
];
pub(in crate::engine::runtime::session) fn configure_environment(
    variables: &mut Vec<(OsString, OsString)>,
) {
    variables.retain(|pair| {
        !ENVIRONMENT
            .iter()
            .map(|entry| entry.0)
            .chain(OUTER_TERMINAL.iter().copied())
            .any(|name| environment_name_equals(&pair.0, name))
    });
    variables.extend(ENVIRONMENT.map(|(name, value)| (name.into(), value.into())));
}
#[derive(Debug, Default)]
struct EmulatorConfiguration {
    history: AtomicUsize,
}
impl TerminalConfiguration for EmulatorConfiguration {
    fn enable_kitty_graphics(&self) -> bool {
        true
    }
    fn scrollback_size(&self) -> usize {
        self.history.load(Ordering::Relaxed)
    }
    fn color_palette(&self) -> ColorPalette {
        ColorPalette::default()
    }
}
pub(super) fn emulator(size: PtySize, writer: Box<dyn Write + Send>) -> wezterm_term::Terminal {
    let configuration = Arc::new(EmulatorConfiguration::default());
    let dimensions = TerminalSize {
        rows: usize::from(size.rows),
        cols: usize::from(size.cols),
        pixel_width: usize::from(size.pixel_width),
        pixel_height: usize::from(size.pixel_height),
        dpi: 0,
    };
    let model = wezterm_term::Terminal::new(
        dimensions,
        Arc::<EmulatorConfiguration>::clone(&configuration),
        PROGRAM,
        VERSION,
        writer,
    );
    configuration.history.store(
        isize::MAX.cast_unsigned() - dimensions.rows,
        Ordering::Relaxed,
    );
    model
}
#[derive(Clone, Default)]
pub(super) struct WindowTitleChanges(Arc<Mutex<Option<String>>>);
impl WindowTitleChanges {
    pub(super) fn take(&self) -> Option<String> {
        self.0.lock().take()
    }
}
impl AlertHandler for WindowTitleChanges {
    fn alert(&mut self, alert: Alert) {
        if let Alert::WindowTitleChanged(title) = alert {
            *self.0.lock() = Some(title);
        }
    }
}
#[derive(Clone)]
pub(super) struct PtyResponder {
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    failure: Arc<Mutex<Option<String>>>,
}
impl PtyResponder {
    pub(super) fn new(writer: Arc<Mutex<Box<dyn Write + Send>>>) -> Self {
        Self {
            writer,
            failure: Arc::default(),
        }
    }
    pub(super) fn check(&self) -> Result<()> {
        if let Some(message) = self.failure.lock().as_deref() {
            bail!("{message}");
        }
        Ok(())
    }
    fn report<T>(&self, result: io::Result<T>) -> io::Result<T> {
        if let Err(error) = result.as_ref() {
            let message = format!("failed to answer terminal host query: {error}");
            tracing::error!("{message}");
            *self.failure.lock() = Some(message);
        }
        result
    }
}
impl Write for PtyResponder {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        tracing::debug!(bytes = ?buf, "writing terminal host query reply");
        let written = self.writer.lock().write_all(buf);
        self.report(written)?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        let flushed = self.writer.lock().flush();
        self.report(flushed)
    }
}
