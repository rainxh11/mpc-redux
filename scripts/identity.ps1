# Called on the build copy by overlay.ps1. Leave the engine version macros
# alone because MPC-BE uses them for compatibility checks as well.
param([string]$Root, [string]$App, [string]$Original)
$ErrorActionPreference = 'Stop'
$manifest = [IO.File]::ReadAllText("$Root/Cargo.toml")
if ($manifest -notmatch '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"') { throw 'Missing player version' }
$version = $Matches[1]

function Set-PlayerVersion([string]$resources) {
    $numeric = $version.Replace('.', ',') + ',0'
    $resources = $resources.Replace('MPC_VERSION_FULL_NUM', $numeric).Replace('MPC_VERSION_NUM', $numeric)
    $resources = $resources.Replace('MPC_VERSION_FULL_STR', """$version""").Replace('MPC_VERSION_STR', """$version""")
    $resources = $resources -replace 'VALUE "Comments", .*', 'VALUE "Comments", "Based on MPC-BE 1.9.3, MPC-HC and Media Player Classic by Gabest"'
    $resources = $resources.Replace('MPC_COMP_NAME_STR', '"MPC-REDUX contributors"')
    $resources = $resources.Replace('"MPC-BE x64"', '"MPC-REDUX"').Replace('"MPC-BE"', '"MPC-REDUX"')
    $resources = $resources -creplace '"mpc-be(?:64)?(\.exe)?"', '"MPC-REDUX$1"'
    if (!$resources.Contains('VALUE "OriginalFilename", "MPC-REDUX.exe"')) { throw 'Missing player VERSIONINFO' }
    return $resources
}

& "$PSScriptRoot/icon-resources.ps1" -Root $Root -App $App -Original $Original
$rc = [IO.File]::ReadAllText("$Original/mplayerc.rc")
# Keep the upstream credits and links in its original resource.
$rc = $rc -replace '(?m)^(?!.*(?:https://|MPC-BE Team|MPC-BE Compiler))(.*)MPC-BE', '$1MPC-REDUX'
$rc = $rc -replace 'IDS_APP_DESCRIPTION\s+"[^"]+"', 'IDS_APP_DESCRIPTION     "MPC-REDUX media player for Windows, based on MPC-BE 1.9.3."'
Write-OverlayFile 'mplayerc.rc' $rc
$formats = [IO.File]::ReadAllText("$Original/PPageFormats.h")
$formats = $formats.Replace('enum autoplay_t {','public: enum autoplay_t {').Replace('void AddAutoPlayToRegistry(', 'static void AddAutoPlayToRegistry(').Replace('bool IsAutoPlayRegistered(', 'static bool IsAutoPlayRegistered(')
Write-OverlayFile 'PPageFormats.h'  ($formats.Replace('MPC-BE.ShellExt', 'MPC-REDUX.ShellExt'))
