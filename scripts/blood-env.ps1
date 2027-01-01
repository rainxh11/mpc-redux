# Dot-source in a build child process. Blood's Windows linker needs the x64
# native tools environment even when building a headless unit test.
$ErrorActionPreference = 'Stop'
$vswhere = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Microsoft Visual Studio/Installer/vswhere.exe'
$vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (!$vs) { throw 'Install the Visual Studio x64 C++ build tools and the Windows SDK.' }
$vcvars = Join-Path $vs 'VC/Auxiliary/Build/vcvars64.bat'
$variables = & $env:ComSpec /d /c ('call "{0}" >nul && set' -f $vcvars)
if ($LASTEXITCODE) { throw 'Failed to initialize the x64 native toolchain.' }
foreach ($line in $variables) {
    if ($line -match '^(Path|LIB|LIBPATH|INCLUDE|WindowsSdkDir|WindowsSDKVersion|VCToolsInstallDir)=(.*)$') {
        [Environment]::SetEnvironmentVariable($Matches[1], $Matches[2], 'Process')
    }
}
$env:REDUX_CLANG = (Get-Command clang.exe -CommandType Application -ErrorAction Stop).Source
$env:BLOOD_CPU = 'generic'
