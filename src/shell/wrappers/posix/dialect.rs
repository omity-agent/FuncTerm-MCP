use crate::foundation::contract::{COMMAND_DIRECTORY_ENV, COMMAND_ID_ENV};
#[derive(Clone, Copy)]
pub(in crate::shell::wrappers) enum PosixDialect {
    Bash,
    Zsh,
}
impl PosixDialect {
    pub(in crate::shell::wrappers) const fn emulate(self) -> &'static str {
        match self {
            Self::Bash => "",
            Self::Zsh => "    emulate -L zsh\n    setopt sh_word_split\n",
        }
    }
    pub(super) fn previous_flags(self) -> String {
        match self {
            Self::Bash => format!(
                r#"    had_previous_command_id_@VAR_SUFFIX@=0
	    had_previous_command_directory_@VAR_SUFFIX@=0
	    if [ "${{{COMMAND_ID_ENV}+x}}" ]; then
	        had_previous_command_id_@VAR_SUFFIX@=1
	    fi
	    if [ "${{{COMMAND_DIRECTORY_ENV}+x}}" ]; then
	        had_previous_command_directory_@VAR_SUFFIX@=1
	    fi"#
            ),
            Self::Zsh => format!(
                "    had_previous_command_id_@VAR_SUFFIX@=${{+{COMMAND_ID_ENV}}}\n    had_previous_command_directory_@VAR_SUFFIX@=${{+{COMMAND_DIRECTORY_ENV}}}"
            ),
        }
    }
    pub(super) const fn cd(self) -> &'static str {
        match self {
            Self::Bash => "builtin cd",
            Self::Zsh => "builtin cd --",
        }
    }
    pub(super) fn test_arg(self, arg: &str) -> String {
        match self {
            Self::Bash => format!("[ \"${arg}\" = 1 ]"),
            Self::Zsh => format!("[[ \"${arg}\" == 1 ]]"),
        }
    }
}
