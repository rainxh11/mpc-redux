param([Parameter(Mandatory)][string]$Source, [Parameter(Mandatory)][string]$Root)
$ErrorActionPreference = 'Stop'
$original = Join-Path $Root 'MPC-BE-1.9.3/src/Subtitles/VobSubFile.cpp'
$target = Join-Path $Source 'src/Subtitles/VobSubFile.cpp'
$body = [IO.File]::ReadAllText($original)
# CVobSubFile::Save creates a temporary provider. Copy the display settings,
# never the live decoder's cached image and owning pixel buffers. Compact
# packet offsets in the temporary index only, leaving playback seekable.
$settings = '*(CVobSubSettings*)this = *(CVobSubSettings*)&vsf;'
$cue = 'SubPos& sp = src.subpos[j];'
if (!$body.Contains($settings) -or !$body.Contains($cue)) {
    throw 'Unexpected VobSub export implementation'
}
$fields = 'size','x','y','org','scale_x','scale_y','alpha','iSmooth','fadein','fadeout',
          'bAlign','alignhor','alignver','toff','bOnlyShowForcedSubs','bCustomPal','tridx'
$copy = foreach ($field in $fields) { "m_$field = vsf.m_$field;" }
$copy += 'memcpy(m_orgpal, vsf.m_orgpal, sizeof(m_orgpal));'
$copy += 'memcpy(m_cuspal, vsf.m_cuspal, sizeof(m_cuspal));'
$body = $body.Replace($settings, ($copy -join ([Environment]::NewLine + [char]9)))
$body = $body.Replace($cue, 'SubPos sp = src.subpos[j];')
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
