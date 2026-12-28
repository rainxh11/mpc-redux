param([string]$Original, [string]$App, [string]$Root)
$ErrorActionPreference = 'Stop'
$body = [IO.File]::ReadAllText("$Original/MiniDump.cpp")
$start = $body.IndexOf("`tif (szResult[0]) {")
$end = $body.IndexOf("`n`r`n`treturn retval;", $start)
if ($end -lt 0 -and $start -ge 0) { $end = $body.IndexOf("`n`n`treturn retval;", $start) }
if ($start -lt 0 -or $end -le $start) { throw 'Unexpected MiniDump notification block' }
$old = $body.Substring($start, $end - $start)
if (!$old.Contains('MessageBoxW(') -or !$old.Contains('sourceforge.net/p/mpcbe/tickets/')) { throw 'Unexpected upstream crash dialog' }
$body = $body.Remove($start, $end - $start).Insert($start, "`tif (szResult[0] && canopy_crash_signal(szResult) == IDNO) retval = EXCEPTION_CONTINUE_SEARCH;")
$body = $body.Replace('ResStr(IDS_MPC_CRASH)', 'L"MPC-REDUX terminated unexpectedly.\nCrash dump: %s"')
$body = $body.Replace('ResStr(IDS_MPC_MINIDUMP_FAIL)', 'L"Failed to create crash dump: %s (error %d)"')
$body = $body.Replace(', strDumpPath);', ', strDumpPath.GetString());').Replace(', strDumpPath, GetLastError());', ', strDumpPath.GetString(), GetLastError());')
$body = $body.Replace('#include "MiniDump.h"', "#include `"MiniDump.h`"`n#include `"crash_report.h`"")
if ($body -match 'MessageBoxW\(|sourceforge\.net/p/mpcbe/tickets|IDS_MPC_CRASH|IDS_MPC_MINIDUMP_FAIL' -or !$body.Contains('canopy_crash_signal(szResult)')) { throw 'Residual legacy crash dialog' }
[IO.File]::WriteAllText("$App/MiniDump.cpp", $body, [Text.UTF8Encoding]::new($true))
