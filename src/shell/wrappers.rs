mod posix;
mod runners;
mod variables;
#[cfg(unix)]
pub(super) use posix::bash_wrapper;
pub(super) use posix::zsh_wrapper;
pub(super) use runners::{cmd_dispatcher, cmd_wrapper, nushell_wrapper, powershell_wrapper};
pub(in crate::shell) use variables::{
    VariableNamespace, quoted_protected_environment_names, startup_environment,
};
