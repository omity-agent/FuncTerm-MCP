mod console_bridge;
mod helper_process;
mod stream_capture;
mod submission_state;
use super::super::{VariableNamespace, variables};
use crate::foundation::contract::POWERSHELL_DISPATCHER_FUNCTION;
pub(in crate::shell) fn wrapper() -> String {
    static SCRIPT: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let helper = helper_process::SOURCE;
        let capture = stream_capture::source();
        let bridge = console_bridge::SOURCE;
        let submission = submission_state::source();
        let protected = variables::powershell_protected_environment_names();
        let input = format!(
            r"Import-Module -Name PSReadLine -ErrorAction Stop
Set-PSReadLineOption -HistorySaveStyle SaveNothing -AddToHistoryHandler {{
    param($line_@VAR_SUFFIX@)
    $line_@VAR_SUFFIX@ -ne '. {POWERSHELL_DISPATCHER_FUNCTION}'
}}
Set-PSReadLineKeyHandler -Chord Enter -Function AcceptLine
$script:submission_@VAR_SUFFIX@ = [FuncTermSubmission]::new(
    $Host.Runspace, $Host, $ExecutionContext, @({protected})
)
function global:PSConsoleHostReadLine {{
    $previousStatus_@VAR_SUFFIX@ = $?
    Microsoft.PowerShell.Core\Set-StrictMode -Off
    $line_@VAR_SUFFIX@ = [Microsoft.PowerShell.PSConsoleReadLine]::ReadLine(
        $Host.Runspace, $ExecutionContext, $previousStatus_@VAR_SUFFIX@
    )
    if ($line_@VAR_SUFFIX@ -ne '. {POWERSHELL_DISPATCHER_FUNCTION}') {{ return $line_@VAR_SUFFIX@ }}
    $receipt_@VAR_SUFFIX@ = $script:submission_@VAR_SUFFIX@.Claim() | Microsoft.PowerShell.Utility\ConvertFrom-Json
    $source_@VAR_SUFFIX@ = $script:submission_@VAR_SUFFIX@.Accept(
        $receipt_@VAR_SUFFIX@.command_id, $receipt_@VAR_SUFFIX@.directory, $receipt_@VAR_SUFFIX@.separate_output
    )
    [Microsoft.PowerShell.PSConsoleReadLine]::AddToHistory($source_@VAR_SUFFIX@)
    $source_@VAR_SUFFIX@
}}"
        );
        format!("{IMPORTS}\n{helper}\n{capture}\n{bridge}\n{submission}\n'@\n{input}")
    });
    VariableNamespace::new().render(&SCRIPT)
}
const IMPORTS: &str = "Add-Type -TypeDefinition @'
using System;
using System.IO;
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
