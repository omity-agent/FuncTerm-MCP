mod cmd;
mod nu;
mod posix;
mod pwsh;
pub(in crate::shell) use cmd::{cmd_dispatcher, wrapper as cmd_wrapper};
pub(in crate::shell) use nu::wrapper as nushell_wrapper;
pub(in crate::shell) use pwsh::wrapper as powershell_wrapper;
mod variables;
#[cfg(unix)]
pub(super) use posix::bash_wrapper;
pub(super) use posix::zsh_wrapper;
pub(in crate::shell) use variables::{
    VariableNamespace, quoted_protected_environment_names, startup_environment,
};
