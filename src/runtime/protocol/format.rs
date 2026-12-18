use super::{
    Attachment, CommandOutput, CommandView, Payload, RichText, ShellPresentation, ViewResult,
};
impl Payload {
    pub(crate) fn into_plain_text(self) -> String {
        match self {
            Self::Pong => element("PONG", ""),
            Self::ShutdownComplete => element("DAEMON_STOPPED", ""),
            Self::TabCreated { tab_id } => tab_created_plain_text(&tab_id),
            Self::TabClosed { tab_id } => element("TAB_CLOSED", &tab_id),
            Self::KeyboardWritten { view } => view.plain_text(false, None),
            Self::CommandAccepted { command_id, view } => view.plain_text(false, Some(&command_id)),
            Self::View(view) => view.into_plain_text(),
        }
    }
}
impl ViewResult {
    pub(crate) fn into_plain_text(self) -> String {
        self.plain_text(true, None)
    }
    fn plain_text(self, include_alive: bool, command_id: Option<&str>) -> String {
        match self {
            Self::Tab {
                shell,
                screen,
                note,
            } => tab_document(&shell.presentation(include_alive), &screen, &note).replay(),
            Self::Command {
                shell,
                command,
                note,
                end_reason: _,
            } => command_document(
                &shell.presentation(include_alive),
                &command,
                &note,
                command_id,
            )
            .replay(),
        }
    }
}
#[must_use = "the returned text contains the line terminator"]
pub(crate) fn line_terminated(mut text: String) -> String {
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text
}
pub(crate) fn tab_created_plain_text(tab_id: &str) -> String {
    element("TAB_ID", tab_id)
}
#[derive(Default)]
pub(crate) struct Document {
    pub(crate) text: String,
    pub(crate) images: Vec<Attachment>,
}
impl Document {
    fn with_shell(shell: &ShellPresentation<'_>) -> Self {
        let mut text = String::with_capacity(512 + shell.cwd.len() + shell.title.len());
        let tag = open(&mut text, "SHELL");
        if let Some(alive) = shell.alive {
            append_element(&mut text, "ALIVE", boolean(alive));
        }
        append_element(&mut text, "TITLE", shell.title);
        append_element(&mut text, "TYPE", shell.shell_type);
        append_element(&mut text, "CWD", &shell.cwd);
        append_element(&mut text, "IDLE", boolean(shell.idle));
        close(&mut text, tag);
        Self {
            text,
            images: Vec::new(),
        }
    }
    fn append(&mut self, tag: &str, stream: &RichText) {
        let offset = append_element(&mut self.text, tag, &stream.text);
        self.images.extend(
            stream
                .images
                .iter()
                .map(|item| item.in_document(&stream.text, offset)),
        );
    }
    fn replay(self) -> String {
        if self.images.is_empty() {
            return self.text;
        }
        let mut rendered = String::new();
        let mut start = 0;
        for item in self.images {
            rendered.push_str(self.text.get(start..item.offset).unwrap());
            item.picture.replay(&mut rendered);
            start = item.next_text_offset();
        }
        rendered.push_str(self.text.get(start..).unwrap());
        rendered
    }
}
pub(crate) fn tab_document(
    shell: &ShellPresentation<'_>,
    screen: &RichText,
    note: &str,
) -> Document {
    let mut doc = Document::with_shell(shell);
    doc.append("SCREEN", screen);
    append_element(&mut doc.text, "NOTE", note);
    doc
}
pub(crate) fn command_document(
    shell: &ShellPresentation<'_>,
    command: &CommandView,
    note: &str,
    command_id: Option<&str>,
) -> Document {
    let mut doc = Document::with_shell(shell);
    let tag = open(&mut doc.text, "COMMAND");
    if let Some(id) = command_id {
        append_element(&mut doc.text, "COMMAND_ID", id);
    }
    #[expect(
        clippy::pattern_type_mismatch,
        reason = "borrow rich output to preserve attachment offsets"
    )]
    match &command.output {
        CommandOutput::Separated { stdout, stderr } => {
            doc.append("STDOUT", stdout);
            doc.append("STDERR", stderr);
        }
        CommandOutput::Terminal { output } => doc.append("OUTPUT", output),
    }
    append_element(
        &mut doc.text,
        "TOTAL_OUTPUT_TOKENS",
        &command.total_output_tokens.to_string(),
    );
    let exit_code = command
        .exit_code
        .map_or_else(String::new, |code| code.to_string());
    append_element(&mut doc.text, "EXIT_CODE", &exit_code);
    append_element(
        &mut doc.text,
        "TIME_CONSUMPTION",
        &super::time_consumption::adaptive(command.time_consumption),
    );
    append_element(&mut doc.text, "FINISHED", boolean(command.finished));
    close(&mut doc.text, tag);
    append_element(&mut doc.text, "NOTE", note);
    doc
}
const fn boolean(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}
fn open(text: &mut String, tag: &str) -> core::ops::Range<usize> {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push('<');
    let start = text.len();
    let mut bits = rand::random::<u32>();
    assert!(tag.len() <= 32, "tag exceeds the random casing mask");
    for letter in tag.chars() {
        text.push(if bits & 1 == 0 {
            letter.to_ascii_lowercase()
        } else {
            letter.to_ascii_uppercase()
        });
        bits >>= 1_u32;
    }
    let name = start..text.len();
    text.push_str(">\n");
    name
}
fn close(text: &mut String, name: core::ops::Range<usize>) {
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str("</");
    text.extend_from_within(name);
    text.push('>');
}
fn append_element(text: &mut String, tag: &str, content: &str) -> usize {
    let name = open(text, tag);
    let offset = text.len();
    text.push_str(content);
    close(text, name);
    offset
}
fn element(tag: &str, content: &str) -> String {
    let mut text = String::new();
    append_element(&mut text, tag, content);
    text
}
