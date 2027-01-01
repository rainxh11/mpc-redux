param([Parameter(Mandatory)][string]$Out, [Parameter(Mandatory)][version]$Version)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/blood-env.ps1"
$root = Split-Path -Parent $PSScriptRoot
New-Item -ItemType Directory -Path "$Out/res" -Force | Out-Null
& "$PSScriptRoot/icon-resources.ps1" -Root $root -App $Out -Standalone
$tuple = $Version.Major,$Version.Minor,$Version.Build,0 -join ','
@"
#include <winver.h>
#include "icons.rc"
1 VERSIONINFO
 FILEVERSION $tuple
 PRODUCTVERSION $tuple
 FILEFLAGSMASK VS_FFI_FILEFLAGSMASK
 FILEFLAGS VS_FF_PRERELEASE
 FILEOS VOS_NT_WINDOWS32
 FILETYPE VFT_APP
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904b0"
  BEGIN
   VALUE "ProductName", "MPC-REDUX Blood (experimental)\0"
   VALUE "FileDescription", "MPC-REDUX experimental Blood player\0"
   VALUE "OriginalFilename", "MPC-REDUX-Blood.exe\0"
   VALUE "InternalName", "MPC-REDUX-Blood\0"
   VALUE "FileVersion", "$Version.0\0"
   VALUE "ProductVersion", "$Version\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x0409, 1200
 END
END
"@ | Set-Content -LiteralPath "$Out/player.rc" -Encoding ascii
Push-Location -LiteralPath $Out
try {
    & rc.exe /nologo /fo player.res player.rc
    if ($LASTEXITCODE) { throw 'Windows SDK resource compiler failed' }
} finally {
    Pop-Location
}
