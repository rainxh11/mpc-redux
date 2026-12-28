$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$native = [IO.File]::ReadAllText("$root/MPC-BE-1.9.3/src/apps/mplayerc/PPageSoundProcessing.cpp")
$decoder = [regex]::Match($native, 'pEFC->Flt_SetBool\("stereodownmix"[^;]+;')
$start = $native.IndexOf('pASF->SetChannelMixer(')
$end = $native.IndexOf("`n`t}", $start)
if (!$decoder.Success -or $start -lt 0 -or $end -le $start) { throw 'Original audio apply anchors changed' }
$cache = Join-Path $root '.cache/audio-processing-test'
New-Item -ItemType Directory -Force -Path $cache | Out-Null
[IO.File]::WriteAllText((Join-Path $cache 'audio_processing_expected.inc'), $decoder.Value + "`n" + $native.Substring($start, $end - $start))
$dev = 'C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat'
Push-Location $root
try {
    $compile = 'cl.exe /nologo /std:c++20 /EHsc /MT /I"{0}" tests\audio_processing.cpp /Fo"{0}\audio_processing.obj" /Fe"{0}\audio_processing.exe"' -f $cache
    & cmd.exe /d /c ('call "{0}" -arch=amd64 -host_arch=amd64 >nul && {1}' -f $dev,$compile)
    if ($LASTEXITCODE) { throw 'Audio processing test failed to compile' }
    & "$cache/audio_processing.exe"
    if ($LASTEXITCODE) { throw 'Audio processing test failed' }
} finally { Pop-Location }
