mod channel;
mod console_bridge;
mod stream_capture;
mod submission_state;
use super::super::{VariableNamespace, variables};
pub(in crate::shell) fn wrapper() -> String {
    static SCRIPT: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let channel = channel::SOURCE;
        let capture = stream_capture::source();
        let bridge = console_bridge::SOURCE;
        let submission = submission_state::source();
        let protected = variables::powershell_protected_environment_names();
        let input = format!(
            "Import-Module -Name PSReadLine -ErrorAction Stop
Set-PSReadLineOption -HistorySaveStyle SaveNothing
$script:submission_@VAR_SUFFIX@ = [FuncTermSubmission]::new(
    $Host.Runspace, $Host, $ExecutionContext, @({protected})
)
function global:PSConsoleHostReadLine {{
    try {{
        $script:submission_@VAR_SUFFIX@.Accept()
    }} catch {{
        [Console]::Error.WriteLine($_.Exception.Message)
        [Environment]::Exit(1)
    }}
}}"
        );
        format!("{IMPORTS}\n{channel}\n{capture}\n{bridge}\n{submission}\n'@\n{input}")
    });
    VariableNamespace::new().render(&SCRIPT)
}
const IMPORTS: &str = "Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Text.Json;
using System.Linq;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Collections.Generic;
using System.Collections.ObjectModel;
using System.Globalization;
using System.Management.Automation;
using System.Management.Automation.Host;
using System.Management.Automation.Runspaces;
using System.Reflection;
using System.Security;";
