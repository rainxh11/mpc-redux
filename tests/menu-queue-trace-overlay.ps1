<# Test-only overlay for the already-isolated native source. It never touches
the shared native cache or production files. Apply only after reviewing both
this script and tests/support/menu_trace.rs. Rebuild the isolated Rust staticlib first.
8/9: VK, raw low 32-bit lParam, state bits. State bits: Shift=1, Ctrl=2,
Alt=4, Win=8, GetFocus==UI=16, GetActiveWindow==UI=32. Event 10 is hook
lifecycle (install/removal, succeeded, GetLastError on failure).
#>
param([ValidateSet('Apply', 'Restore')][string]$Action = 'Apply')
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$cache = Join-Path $root '.cache'
$private = Join-Path $cache 'menu-trace-player'
$source = Join-Path $private 'native-source'
$hostFile = Join-Path $source 'src/apps/mplayerc/host.cpp'
$backup = Join-Path $private 'menu-queue-trace-backup'
$original = Join-Path $backup 'host.cpp'
$manifest = Join-Path $backup 'manifest.json'
foreach ($path in @($cache, $private, $source, (Join-Path $source 'src'), (Join-Path $source 'src/apps'), (Join-Path $source 'src/apps/mplayerc'), $hostFile)) {
    $item = Get-Item -LiteralPath $path -Force
    if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) { throw "Reparse point refused: $path" }
}
if ((Resolve-Path -LiteralPath $source).Path -ine [IO.Path]::GetFullPath($source)) { throw 'Private native source resolved outside its expected directory' }
function Hash([string]$path) { (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash }
function Replace-Once([string]$text, [string]$old, [string]$new) {
    $first = $text.IndexOf($old, [StringComparison]::Ordinal)
    if ($first -lt 0 -or $text.IndexOf($old, $first + $old.Length, [StringComparison]::Ordinal) -ge 0) { throw "Anchor missing or ambiguous: $old" }
    return $text.Remove($first, $old.Length).Insert($first, $new)
}
if ($Action -eq 'Restore') {
    if (!(Test-Path -LiteralPath $manifest -PathType Leaf)) { throw 'No complete queue-overlay backup' }
    $dir = Get-Item -LiteralPath $backup -Force
    if (($dir.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) { throw 'Backup is a reparse point' }
    $meta = Get-Content -LiteralPath $manifest -Raw | ConvertFrom-Json
    if ((Hash $hostFile) -ne $meta.patched -or (Hash $original) -ne $meta.original) { throw 'Private host or backup changed; refusing restore' }
    [IO.File]::WriteAllBytes($hostFile, [IO.File]::ReadAllBytes($original))
    Remove-Item -LiteralPath $manifest
    Remove-Item -LiteralPath $original
    Remove-Item -LiteralPath $backup
    Write-Host 'Private native host restored.'
    return
}
if (Test-Path -LiteralPath $backup) { throw 'Existing backup requires inspection before applying' }
Push-Location $root
try {
    $expected = (& git rev-parse 'v0.1.22:native/host.cpp').Trim()
    if ($LASTEXITCODE -ne 0) { throw 'Cannot resolve release host' }
    $actual = (& git hash-object '--path=native/host.cpp' $hostFile).Trim()
    if ($LASTEXITCODE -ne 0 -or $actual -ne $expected) { throw 'Private host differs from v0.1.22' }
} finally { Pop-Location }
$hostBytes = [IO.File]::ReadAllBytes($hostFile)
$baseline = Hash $hostFile
if ([Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($hostBytes)) -ne $baseline) { throw 'Private host changed while reading' }
$text = [IO.File]::ReadAllText($hostFile)
$declaration = @'
extern "C" void canopy_menu_trace_queue(uint32_t kind, uint32_t a, uint32_t b, uint32_t c);
static void menu_trace_stop();
extern "C" int canopy_run();
'@
$text = Replace-Once $text 'extern "C" int canopy_run();' $declaration.TrimEnd("`r", "`n")
$text = Replace-Once $text '    int status = canopy_run();' "    int status = canopy_run();`n    menu_trace_stop();"
$implementation = @'
// Thread-local, private-build-only queue observation. Do not consume messages.
static thread_local HHOOK menuTraceHook = nullptr;
static thread_local HWND menuTraceWindow = nullptr;
static bool menu_trace_navigation(WPARAM key) {
    switch (key) {
        case VK_TAB: case VK_UP: case VK_DOWN: case VK_LEFT: case VK_RIGHT:
        case VK_HOME: case VK_END: case VK_PRIOR: case VK_NEXT:
        case VK_RETURN: case VK_ESCAPE: return true;
        default: return false;
    }
}
static LRESULT CALLBACK menu_trace_hook(int code, WPARAM removal, LPARAM data) {
    if (code >= 0 && removal == PM_REMOVE && data && menuKeys) {
        const auto* msg = reinterpret_cast<const MSG*>(data);
        if (msg->hwnd == menuTraceWindow &&
            (msg->message == WM_KEYDOWN || msg->message == WM_KEYUP) &&
            menu_trace_navigation(msg->wParam)) {
            const uint32_t state = (GetKeyState(VK_SHIFT) < 0 ? 1u : 0u)
                | (GetKeyState(VK_CONTROL) < 0 ? 2u : 0u)
                | (GetKeyState(VK_MENU) < 0 ? 4u : 0u)
                | ((GetKeyState(VK_LWIN) < 0 || GetKeyState(VK_RWIN) < 0) ? 8u : 0u)
                | (GetFocus() == menuTraceWindow ? 16u : 0u)
                | (GetActiveWindow() == menuTraceWindow ? 32u : 0u);
            canopy_menu_trace_queue(msg->message == WM_KEYDOWN ? 8u : 9u,
                static_cast<uint32_t>(msg->wParam), static_cast<uint32_t>(msg->lParam), state);
        }
    }
    return CallNextHookEx(menuTraceHook, code, removal, data);
}
static void menu_trace_start(HWND ui) {
    DWORD thread = GetWindowThreadProcessId(ui, nullptr);
    if (!thread || thread != GetCurrentThreadId() || menuTraceHook) {
        canopy_menu_trace_queue(10, 1, 0, ERROR_INVALID_THREAD_ID);
        return;
    }
    menuTraceWindow = ui;
    menuTraceHook = SetWindowsHookExW(WH_GETMESSAGE, menu_trace_hook, nullptr, thread);
    const DWORD error = menuTraceHook ? ERROR_SUCCESS : GetLastError();
    canopy_menu_trace_queue(10, 1, menuTraceHook ? 1u : 0u, error);
    if (!menuTraceHook) menuTraceWindow = nullptr;
}
static void menu_trace_stop() {
    if (!menuTraceHook) return;
    const BOOL removed = UnhookWindowsHookEx(menuTraceHook);
    const DWORD error = removed ? ERROR_SUCCESS : GetLastError();
    canopy_menu_trace_queue(10, 2, removed ? 1u : 0u, error);
    if (removed) { menuTraceHook = nullptr; menuTraceWindow = nullptr; }
}

static LRESULT CALLBACK input_proc(HWND hwnd, UINT msg, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR) {
'@
$anchor = 'static LRESULT CALLBACK input_proc(HWND hwnd, UINT msg, WPARAM w, LPARAM l, UINT_PTR id, DWORD_PTR) {'
$text = Replace-Once $text $anchor $implementation.TrimEnd("`r", "`n")
$text = Replace-Once $text '        RemoveWindowSubclass(hwnd, input_proc, id);' "        if (hwnd == menuTraceWindow) menu_trace_stop();`n        RemoveWindowSubclass(hwnd, input_proc, id);"
$text = Replace-Once $text '    DragAcceptFiles(ui, TRUE);' "    menu_trace_start(ui);`n    DragAcceptFiles(ui, TRUE);"
if ((Hash $hostFile) -ne $baseline) { throw 'Private host changed while preparing overlay' }
New-Item -ItemType Directory -Path $backup | Out-Null
try {
    [IO.File]::WriteAllBytes($original, $hostBytes)
    [IO.File]::WriteAllText($hostFile, $text, [Text.UTF8Encoding]::new($false))
    @{ original = (Hash $original); patched = (Hash $hostFile) } | ConvertTo-Json | Set-Content -LiteralPath $manifest -Encoding utf8
} catch {
    if (Test-Path -LiteralPath $original) { [IO.File]::WriteAllBytes($hostFile, [IO.File]::ReadAllBytes($original)) }
    if (Test-Path -LiteralPath $manifest) { Remove-Item -LiteralPath $manifest }
    if (Test-Path -LiteralPath $original) { Remove-Item -LiteralPath $original }
    if (Test-Path -LiteralPath $backup) { Remove-Item -LiteralPath $backup }
    throw
}
Write-Host 'Queue trace overlay applied to private native host. Restore after the probe.'
