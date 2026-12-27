param(
    [Parameter(Mandatory)][string]$Main,
    [Parameter(Mandatory)][string]$Original,
    [Parameter(Mandatory)][string]$App,
    [Parameter(Mandatory)][string]$Root
)
$ErrorActionPreference = 'Stop'
$pattern = '(?s)void CMainFrame::OnFileSaveSubtitle\(\)\s*\{.*?\r?\n\}'
if ([regex]::Matches($Main, $pattern).Count -ne 1) { throw 'Missing Save Subtitle command' }
$include = [IO.File]::ReadAllText("$Root/native/save_subtitle.inc")
$path = Join-Path $App 'canopy_save_subtitle.inc'
if (!(Test-Path -LiteralPath $path) -or [IO.File]::ReadAllText($path) -cne $include) {
    [IO.File]::WriteAllText($path, $include, [Text.UTF8Encoding]::new($false))
}
$Main = $Main -replace $pattern, @'
#include "canopy_save_subtitle.inc"
void CMainFrame::OnFileSaveSubtitle()
{
    extern BOOL canopy_queue(UINT);
    canopy_queue(ID_FILE_SAVE_SUBTITLE);
}
'@
$Main.Replace('#include "SaveTextFileDialog.h"', '#include "FileDialogs.h"')
