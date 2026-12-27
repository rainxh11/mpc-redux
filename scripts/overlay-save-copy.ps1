param(
    [Parameter(Mandatory)][string]$Main,
    [Parameter(Mandatory)][string]$Original,
    [Parameter(Mandatory)][string]$App,
    [Parameter(Mandatory)][string]$Root
)
$ErrorActionPreference = 'Stop'
# Share the archive's format detection, yt-dlp track layout and codec-specific
# FFmpeg mapping. The generated include has no dialog or transfer lifecycle.
function Get-CopyFragment([string]$Text, [string]$Start, [string]$End) {
    $i = $Text.IndexOf($Start, [StringComparison]::Ordinal)
    if ($i -lt 0) { throw "Missing Save Copy fragment $Start" }
    $j = $Text.IndexOf($End, $i, [StringComparison]::Ordinal)
    if ($j -lt 0) { throw "Missing Save Copy terminator $End" }
    return $Text.Substring($i, $j - $i).TrimEnd()
}
$source = [IO.File]::ReadAllText("$Original/MainFrm.cpp")
$header = [IO.File]::ReadAllText("$Original/SaveTaskDlg.h")
$task = [IO.File]::ReadAllText("$Original/SaveTaskDlg.cpp")
$handler = Get-CopyFragment $source 'void CMainFrame::OnFileSaveAs()' 'void CMainFrame::OnUpdateFileSaveAs'
$name = Get-CopyFragment $handler 'CStringW dstFilename;' 'if (dstFilename.IsEmpty())'
$name = $name.Replace('m_pGB', 'frame->m_pGB').Replace('m_YtDlp', 'frame->m_YtDlp')
$item = Get-CopyFragment $header 'struct SaveItem_t {' 'HICON m_hIcon'
# The audio-only branch contains the same empty-list check.
$plan = Get-CopyFragment $task 'if (ytdlp.GetFilesCount())' 'SetLangDefault("en");'
$plan = $plan -replace '(?s)\s*if \(m_saveItems.empty\(\)\) \{\s*hr = E_INVALIDARG;\s*return;\s*\}\s*$', ''
$lang = Get-CopyFragment $task 'void CSaveTaskDlg::SetLangDefault' 'bool CSaveTaskDlg::IsCompleteOk'
$lang = $lang.Replace('CSaveTaskDlg::','')
$argsText = Get-CopyFragment $task 'const CStringW finalext =' 'SHELLEXECUTEINFOW execinfo'
$argsText = $argsText -replace 'const CStringW tmpfile\s*=.*?;', ''
$argsText = $argsText.Replace('CStringW strArgs = L"-y";','CStringW strArgs = L"-nostdin -n";')
if ($plan.Contains('E_INVALIDARG') -or $argsText.Contains('const CStringW tmpfile') -or !$argsText.Contains('-nostdin -n')) {
    throw 'Unexpected Save Copy task layout'
}
$include = @"
$item
static CStringW suggested(CMainFrame* frame, const CStringW& srcPath) {
    $name
    return dstFilename;
}
void plan(const CStringW& srcPath, const CStringW& dstPath, const YT_DLP& ytdlp) {
    $plan
}
$lang
CStringW arguments(const CStringW& tmpfile) const {
    $argsText
    return strArgs;
}
"@
$path = Join-Path $App 'canopy_save_plan.inc'
if (!(Test-Path -LiteralPath $path) -or [IO.File]::ReadAllText($path) -cne $include) {
    [IO.File]::WriteAllText($path, $include, [Text.UTF8Encoding]::new($false))
}
$pattern = '(?s)void CMainFrame::OnFileSaveAs\(\)\s*\{.*?\r?\n\}'
if ([regex]::Matches($Main, $pattern).Count -ne 1) { throw 'Missing Save Copy command' }
$Main = $Main -replace $pattern, @'
void CMainFrame::OnFileSaveAs()
{
    extern BOOL canopy_queue(UINT);
    canopy_queue(ID_FILE_SAVE_COPY);
}
'@
$Main.Replace('#include "SaveTaskDlg.h"', '').Replace('#include "SaveFFmpegDialog.h"', '')
