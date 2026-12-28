param([Parameter(Mandatory)][string]$Source)
$ErrorActionPreference = 'Stop'
& "$PSScriptRoot/../scripts/overlay.ps1" $Source
$path = Join-Path $Source 'src/apps/mplayerc/host.cpp'
$code = [IO.File]::ReadAllText($path)
$entry = 'extern "C" int mpc_next_command() {'
$inputProc = 'static LRESULT CALLBACK input_proc(HWND hwnd, UINT msg, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR) {'
if (!$code.Contains($entry) -or !$code.Contains($inputProc)) { throw 'Unexpected player input loop' }
$driver = [IO.File]::ReadAllText("$PSScriptRoot/player_input.inc")
$code = $code.Replace($entry, "$driver`n$entry`n    input_test::restore();")
$dequeue = 'pending\.pop_front\(\);\s+return id;'
if ([regex]::Matches($code, $dequeue).Count -ne 1) { throw 'Unexpected command dispatch' }
$code = $code -replace $dequeue, "pending.pop_front();`n    return input_test::dispatch(id);"
$code = $code.Replace($inputProc, "$inputProc`n    if (msg == input_test::message) return input_test::run(hwnd, w);")
[IO.File]::WriteAllText($path, $code)
