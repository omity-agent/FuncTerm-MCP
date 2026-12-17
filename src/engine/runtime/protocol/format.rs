use super::{Attachment, CommandOutput, CommandView, Payload, RichText, ShellView, ViewResult};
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
            } => tab_document(&shell, &screen, &note, include_alive).replay(),
            Self::Command {
                shell,
                command,
                note,
                end_reason: _,
            } => command_document(&shell, &command, &note, include_alive, command_id).replay(),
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
    shell: &ShellView,
    screen: &RichText,
    note: &str,
    include_alive: bool,
) -> Document {
    let mut doc = Document::default();
    append_element(&mut doc.text, "SHELL", &shell_text(shell, include_alive));
    doc.append("SCREEN", screen);
    append_element(&mut doc.text, "NOTE", note);
    doc
}
pub(crate) fn command_document(
    shell: &ShellView,
    command: &CommandView,
    note: &str,
    include_alive: bool,
    command_id: Option<&str>,
) -> Document {
    let mut text = String::new();
    append_element(&mut text, "SHELL", &shell_text(shell, include_alive));
    let mut body = command_text(command, command_id);
    let offset = append_element(&mut text, "COMMAND", &body.text);
    for item in &mut body.images {
        item.offset += offset;
    }
    append_element(&mut text, "NOTE", note);
    body.text = text;
    body
}
fn shell_text(shell: &ShellView, include_alive: bool) -> String {
    let presentation = shell.presentation(include_alive);
    let mut text = String::new();
    if let Some(alive) = presentation.alive {
        append_element(&mut text, "ALIVE", &alive.to_string());
    }
    append_element(&mut text, "TITLE", presentation.title);
    append_element(&mut text, "TYPE", presentation.shell_type);
    append_element(&mut text, "CWD", &presentation.cwd);
    append_element(&mut text, "IDLE", &presentation.idle.to_string());
    text
}
fn command_text(command: &CommandView, command_id: Option<&str>) -> Document {
    let presentation = command.presentation(command_id);
    let exit_code = presentation
        .exit_code
        .map_or_else(String::new, |code| code.to_string());
    let mut doc = Document::default();
    if let Some(id) = presentation.command_id {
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
        &presentation.total_output_tokens.to_string(),
    );
    append_element(&mut doc.text, "EXIT_CODE", &exit_code);
    append_element(
        &mut doc.text,
        "TIME_CONSUMPTION",
        &super::time_consumption::adaptive(command.time_consumption),
    );
    append_element(
        &mut doc.text,
        "FINISHED",
        &presentation.finished.to_string(),
    );
    doc
}
fn append_element(text: &mut String, tag: &str, content: &str) -> usize {
    let name: String = tag
        .chars()
        .zip(nanoid::rngs::thread_local(tag.len()))
        .map(|(letter, random)| {
            if random.is_multiple_of(2) {
                letter.to_ascii_lowercase()
            } else {
                letter.to_ascii_uppercase()
            }
        })
        .collect();
    if !text.is_empty() {
        text.push('\n');
    }
    text.push('<');
    text.push_str(&name);
    text.push_str(">\n");
    let offset = text.len();
    if !content.is_empty() {
        text.push_str(content);
        if !content.ends_with('\n') {
            text.push('\n');
        }
    }
    text.push_str("</");
    text.push_str(&name);
    text.push('>');
    offset
}
fn element(tag: &str, content: &str) -> String {
    let mut text = String::new();
    append_element(&mut text, tag, content);
    text
}
