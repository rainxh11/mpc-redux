param([Parameter(Mandatory)][string]$Source, [Parameter(Mandatory)][string]$Root)
$ErrorActionPreference = 'Stop'
$original = Join-Path $Root 'MPC-BE-1.9.3/src/Subtitles/VobSubFile.cpp'
$target = Join-Path $Source 'src/Subtitles/VobSubFile.cpp'
$body = [IO.File]::ReadAllText($original)
$start = $body.IndexOf('static unsigned char* RARbuff = nullptr;')
$end = $body.IndexOf('bool CVobSubFile::ReadIfo(CString fn)', $start)
if ($start -lt 0 -or $end -le $start -or !$body.Substring($start, $end - $start).Contains('LoadLibraryW(L"unrar64.dll")')) {
    throw 'VobSub RAR implementation anchors changed'
}
$replacement = [IO.File]::ReadAllText((Join-Path $Root 'native/vobsub_rar.inc')) + "`r`n`r`n"
$body = $body.Remove($start, $end - $start).Insert($start, $replacement)
$body = $body.Replace('#include "unrar.h"', '')
if ([IO.File]::ReadAllText($target) -cne $body) {
    [IO.File]::WriteAllText($target, $body, [Text.UTF8Encoding]::new($true))
}
