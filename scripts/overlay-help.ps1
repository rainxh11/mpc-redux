param(
    [Parameter(Mandatory)][string]$Cpp,
    [Parameter(Mandatory)][string]$Original,
    [Parameter(Mandatory)][string]$App,
    [Parameter(Mandatory)][string]$Root
)
$ErrorActionPreference = 'Stop'
$help = [IO.File]::ReadAllText("$Root/native/command_help.inc")
$Cpp = $Cpp.Replace('#include "CmdLineHelpDlg.h"', '')
$Cpp = $Cpp -creplace '(?s)void CMPlayerCApp::ShowCmdlnSwitches\(\) const\s*\{.*?\r?\n\}', $help.Replace('$', '$$')
$Cpp = $Cpp -creplace '(?s)void CMPlayerCApp::OnHelpShowcommandlineswitches\(\)\s*\{\s*ShowCmdlnSwitches\(\);\s*\}', @'
void CMPlayerCApp::OnHelpShowcommandlineswitches()
{
    extern BOOL canopy_queue(UINT);
    canopy_queue(ID_HELP_SHOWCOMMANDLINESWITCHES);
}
'@
# Preserve MFC cleanup while ignoring the last GPUI message's wParam on startup help.
$Cpp = $Cpp.Replace('return CWinApp::ExitInstance();', @'
const int status = CWinApp::ExitInstance();
    return commandHelpExit >= 0 ? commandHelpExit : status;
'@)
if ($Cpp.Contains('CmdLineHelpDlg') -or !$Cpp.Contains('commandHelpExit = canopy_start_help(') -or
    !$Cpp.Contains('canopy_queue(ID_HELP_SHOWCOMMANDLINESWITCHES);') -or
    !$Cpp.Contains('return commandHelpExit >= 0') -or
    $Cpp -cnotmatch 'CLSW_HELP \| CLSW_UNRECOGNIZEDSWITCH\)\)[^{}]+\{[^{}]*ShowCmdlnSwitches\(\);\s*return FALSE;') {
    throw 'Unexpected MPC-BE command-line help entry points'
}
return $Cpp
