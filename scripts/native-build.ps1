<#
.SYNOPSIS
Prepare and build the supplied MPC-BE 1.9.3 archive, Release x64.
.EXAMPLE
./scripts/native-build.ps1 -PrepareOnly
./scripts/native-build.ps1 -OverlayScript ./scripts/my-overlay.ps1

Preparation is cached. Subsequent calls preserve the working tree and build
incrementally. The overlay receives the absolute source root as its first
positional argument and must be idempotent. Delete the local cache yourself
to start over. Requires VS 2022 C++ 14.44.35207, Windows SDK, git and 7z.
#>
param([switch]$PrepareOnly, [string]$OverlayScript, [ValidateRange(1,8)][int]$Jobs = 8)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$cache = Join-Path $root '.cache/native'
$source = Join-Path $cache 'MPC-BE-1.9.3'
$upstream = Join-Path $cache 'upstream'
$msys = Join-Path $cache 'msys'
$toolRoot = Join-Path $cache 'vctools'
$vs = 'C:/Program Files (x86)/Microsoft Visual Studio/2022/BuildTools'
$vctools = Join-Path $vs 'VC/Tools/MSVC/14.44.35207'
$seven = (Get-Command 7z.exe -ErrorAction Stop).Source
function Check-Native([string]$what) { if ($LASTEXITCODE -ne 0) { throw "$what failed: $LASTEXITCODE" } }
function Download-Checked($url, $path, $sha) {
    if (-not (Test-Path $path) -or (Get-FileHash $path -Algorithm SHA256).Hash -ne $sha) {
        & curl.exe -fL --retry 3 -o $path $url
        Check-Native "Download $url"
    }
    if ((Get-FileHash $path -Algorithm SHA256).Hash -ne $sha) { throw "SHA256 mismatch: $path" }
}
New-Item -ItemType Directory -Force $cache | Out-Null
if (-not (Test-Path "$vctools/bin/Hostx64/x64/cl.exe")) { throw "Required VS toolchain missing: $vctools" }
if (-not (Test-Path $source)) { Copy-Item (Join-Path $root 'MPC-BE-1.9.3') $source -Recurse }
if (-not (Test-Path "$cache/submodules-ready")) {
    if (-not (Test-Path "$upstream/.git")) { & git clone --filter=blob:none --no-checkout https://github.com/Aleksoid1978/MPC-BE.git $upstream; Check-Native 'Clone upstream' }
    & git -C $upstream checkout --detach d4bea9283020566866d6bd414b23b6de11d64ff8; Check-Native 'Checkout release'
    & git -C $upstream submodule update --init --recursive --depth 1; Check-Native 'Fetch submodules'
    foreach ($p in @('distrib/MPC_components','src/ExtLib/BaseClasses','src/ExtLib/Detours','src/ExtLib/nanosvg','src/ExtLib/nv-codec-headers','src/ExtLib/rapidjson','src/ExtLib/vvdec/vvdec')) {
        & robocopy "$upstream/$p" "$source/$p" /E /XD .git /XF .git /NFL /NDL /NJH /NJS /NP | Out-Null
        if ($LASTEXITCODE -ge 8) { throw "Copy submodule $p failed: $LASTEXITCODE" }
    }
    Set-Content "$cache/submodules-ready" '1.9.3 d4bea9283020566866d6bd414b23b6de11d64ff8'
}
if (-not (Test-Path "$msys/mingw/bin/gcc.exe")) {
    $archive = Join-Path $cache 'MSYS.7z'
    Download-Checked 'https://github.com/Aleksoid1978/MSYS/raw/main/MSYS_MinGW-w64_GCC_1521_x86-x64.7z' $archive 'AC66F98F21EBE8271871BC9F6D4F44F8E1EFB9C35E26DED519469746B10B713C'
    & $seven x -y $archive "-o$msys" | Out-Null; Check-Native 'Extract MSYS'
}
if (-not (Test-Path "$toolRoot/atlmfc/lib/x64/mfcs140.lib") -or -not (Test-Path "$toolRoot/atlmfc/lib/x64/atls.lib") -or -not (Test-Path "$toolRoot/atlmfc/include/afxwin.h") -or -not (Test-Path "$toolRoot/atlmfc/src/mfc/afximpl.h")) {
    $packages = @{
        'ATL.Headers' = 'f8d375a254b6cfdbe0e7dc4fe7342d6212052068eb6394070dd932c815adb500'
        'ATL.X64' = '6dd0b7f8079c654db2b8fdaebc74900e8418b5204914a77bde93a5b01ac0998c'
        'ATL.Source' = '534a8ec04575bc942dfeee60227567ba9f578870942d09194029aa286c4b12b4'
        'MFC.Headers' = '9f2fd973b26765c378aa2990a0d7b8296b8cb2b5f8f3ac203dbb9539cff0b8ec'
        'MFC.X64' = '40275c2d5ddcf5e258c122b976e73d5724e0e0f1a3cbb0f602dc701b20c6eb94'
        'MFC.Source' = 'b3fa25220ab43fbeed79fa270bba6a796a533b1c325065265bc3ff6de44c24ef'
        'MFC.MBCS.X64' = '1578af6460697d36fcb7d87e8f64bf4617902875c24a2ae8f40b5545e4bde3d0'
    }
    New-Item -ItemType Directory -Force "$cache/vsix",$toolRoot | Out-Null
    foreach ($entry in $packages.GetEnumerator()) {
        $name = "Microsoft.VC.14.44.17.14.$($entry.Key).base.vsix"
        $file = Join-Path "$cache/vsix" $name
        $url = "https://download.visualstudio.microsoft.com/download/pr/d2fa077f-a814-4fb2-b903-1fca7658d17e/$($entry.Value)/$name"
        Download-Checked $url $file $entry.Value
        & $seven x -y $file "-o$cache/vsix-extract" | Out-Null; Check-Native "Extract $name"
    }
    Get-ChildItem $vctools | ForEach-Object { $target = Join-Path $toolRoot $_.Name; if (-not (Test-Path $target)) { New-Item -ItemType Junction -Path $target -Target $_.FullName | Out-Null } }
    Copy-Item "$cache/vsix-extract/Contents/VC/Tools/MSVC/14.44.35207/atlmfc" $toolRoot -Recurse -Force
}
$env:MPCBE_MSYS = $msys
$env:MPCBE_MINGW = Join-Path $msys 'mingw'
$env:GIT_CEILING_DIRECTORIES = $root
$env:NUMBER_OF_PROCESSORS = "$Jobs"
$env:MPCBE_BUILD_JOBS = "$Jobs"
$env:_CL_ = "/MP$Jobs"
$ffmpegBat = Join-Path $source 'src/ExtLib/ffmpeg/ffmpeg.bat'
$ffmpegText = [IO.File]::ReadAllText($ffmpegBat)
$originalFfmpegText = $ffmpegText
if ($ffmpegText.Contains('SET JOBS=%NUMBER_OF_PROCESSORS%')) {
    $ffmpegText = $ffmpegText.Replace('SET JOBS=%NUMBER_OF_PROCESSORS%', 'SET JOBS=%MPCBE_BUILD_JOBS%')
}
$ffmpegText = $ffmpegText.Replace('make.exe -f ffmpeg.mak', 'make.exe -r -f ffmpeg.mak')
if ($ffmpegText -ne $originalFfmpegText) { [IO.File]::WriteAllText($ffmpegBat, $ffmpegText, [Text.Encoding]::Default) }
$gccVersion = (& "$env:MPCBE_MINGW/bin/gcc.exe" -dumpversion).Trim(); Check-Native 'gcc version'
foreach ($lib in @("$env:MPCBE_MINGW/mpcbe_libs/lib64/libmingwex.a", "$env:MPCBE_MINGW/lib/gcc/x86_64-w64-mingw32/$gccVersion/libgcc.a")) {
    $destination = Join-Path "$source/lib64" (Split-Path $lib -Leaf)
    if (-not (Test-Path $destination) -or (Get-FileHash $lib).Hash -ne (Get-FileHash $destination).Hash) { Copy-Item $lib $destination -Force }
}
if ($OverlayScript) { & (Resolve-Path $OverlayScript).Path $source; if (-not $?) { throw 'Overlay failed' } }
Write-Host "Prepared source: $source"
if ($PrepareOnly) { return }
Push-Location $source
try {
    & cmd.exe /d /c update_revision.cmd
    Check-Native 'Generate revision'
    $msbuild = Join-Path $vs 'MSBuild/Current/Bin/amd64/MSBuild.exe'
    & $msbuild 'mpc-be.sln' /nologo /m:1 /nodeReuse:false /p:Configuration=Release /p:Platform=x64 "/p:VCToolsInstallDir=$toolRoot\" '/consoleloggerparameters:Verbosity=minimal' "/flp:LogFile=$cache/build.log;Verbosity=normal"
    Check-Native 'MSBuild'
} finally { Pop-Location }
