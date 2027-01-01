param([ValidateSet('Apply', 'Restore')][string]$Action = 'Apply')
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$cache = Join-Path $root '.cache'
$source = Join-Path $cache 'release0122-src'
$backup = Join-Path $cache 'menu-trace-overlay-backup'
$menu = Join-Path $source 'src/menu_keys.rs'
$helper = Join-Path $source 'src/menu_trace_test.rs'

foreach ($path in @($cache, $source, (Join-Path $source 'src'))) {
    $item = Get-Item -LiteralPath $path -Force
    if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) { throw "Reparse point refused: $path" }
}
if ((Resolve-Path -LiteralPath $source).Path -ine [IO.Path]::GetFullPath($source)) {
    throw 'Frozen export resolves outside its expected directory'
}
function Hash($path) { (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash }
function Replace-Once([string]$text, [string]$old, [string]$new) {
    $first = $text.IndexOf($old, [StringComparison]::Ordinal)
    if ($first -lt 0 -or $text.IndexOf($old, $first + $old.Length, [StringComparison]::Ordinal) -ge 0) {
        throw "Overlay anchor missing or ambiguous: $old"
    }
    return $text.Remove($first, $old.Length).Insert($first, $new)
}
if ($Action -eq 'Restore') {
    $manifestPath = Join-Path $backup 'manifest.json'
    if (!(Test-Path -LiteralPath $manifestPath -PathType Leaf)) { throw 'No complete overlay backup to restore' }
    $manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
    if ((Hash $menu) -ne $manifest.patchedMenu -or (Hash $helper) -ne $manifest.helper) {
        throw 'Overlay files changed since Apply; refusing to overwrite them'
    }
    $original = Join-Path $backup 'menu_keys.rs'
    if ((Hash $original) -ne $manifest.originalMenu) { throw 'Backup hash mismatch' }
    [IO.File]::WriteAllBytes($menu, [IO.File]::ReadAllBytes($original))
    Remove-Item -LiteralPath $helper
    Remove-Item -LiteralPath $manifestPath
    Remove-Item -LiteralPath $original
    Remove-Item -LiteralPath $backup
    Write-Host 'Frozen menu source restored; generated helper removed.'
    return
}
if ((Test-Path -LiteralPath $backup) -or (Test-Path -LiteralPath $helper)) { throw 'Overlay or backup already exists; inspect before proceeding' }
Push-Location $root
try {
    foreach ($rel in @('src/menu_keys.rs','src/player.rs','src/panels.rs','src/subtitle_menu.rs','src/track_picker.rs','native/host.cpp','scripts/check-track-controls.py','Cargo.toml','Cargo.lock')) {
        $expected = (& git rev-parse "v0.1.22:$rel").Trim()
        if ($LASTEXITCODE -ne 0) { throw "Cannot read tag object: $rel" }
        $actual = (& git hash-object "--path=$rel" (Join-Path $source $rel)).Trim()
        if ($LASTEXITCODE -ne 0 -or $actual -ne $expected) { throw "Frozen export differs from v0.1.22: $rel" }
    }
} finally { Pop-Location }
$text = [IO.File]::ReadAllText($menu)
$text = Replace-Once $text 'use super::{Command, Panel, Player};' "use super::{Command, Panel, Player};`n#[path = `"menu_trace_test.rs`"] mod menu_trace;"
$text = Replace-Once $text '        // Choosers without a Back row return to their actual parent.' @'
        menu_trace::record(7, (from == Panel::Captions) as i64, (to == Panel::Captions) as i64, menu_trace::index(self.focused), self.rows.len() as i64);
        // Choosers without a Back row return to their actual parent.
'@
$text = Replace-Once $text '                if self.focused == Some(index) {' @'
                if self.focused == Some(index) {
                    menu_trace::record(4, index as i64, (row.command != *command) as i64, (row.label != label) as i64, self.count as i64);
'@
$text = Replace-Once $text '        self.rows.truncate(self.count);' @'
        if self.focused.is_some_and(|i| i >= self.count) {
            menu_trace::record(5, menu_trace::index(self.focused), self.count as i64, self.rows.len() as i64, 0);
        }
        self.rows.truncate(self.count);
'@
$text = Replace-Once $text '    pub(super) fn clear_focus(&mut self) {' @'
    pub(super) fn clear_focus(&mut self) {
        menu_trace::record(6, menu_trace::index(self.focused), self.rows.len() as i64, 0, 0);
'@
$text = Replace-Once $text '        let Some(key) = navigation(&e.keystroke.key, e.keystroke.modifiers) else {' @'
        let trace_key = menu_trace::key(&e.keystroke.key);
        if trace_key != 0 {
            let m = e.keystroke.modifiers;
            let bits = (m.shift as i64) | ((m.control as i64) << 1) | ((m.alt as i64) << 2) | ((m.platform as i64) << 3) | ((m.function as i64) << 4);
            menu_trace::record(1, trace_key, bits, e.is_held as i64, menu_trace::index(self.menu_keys.focused));
        }
        let Some(key) = navigation(&e.keystroke.key, e.keystroke.modifiers) else {
'@
$old = @'
        if let Some(command) = self.menu_keys.press(key, e.is_held) {
'@
$new = @'
        menu_trace::record(2, menu_trace::key(key), menu_trace::index(self.menu_keys.focused), self.menu_keys.rows.len() as i64, e.is_held as i64);
        let trace_command = self.menu_keys.press(key, e.is_held);
        menu_trace::record(3, menu_trace::key(key), menu_trace::index(self.menu_keys.focused), self.menu_keys.rows.len() as i64, trace_command.is_some() as i64);
        if let Some(command) = trace_command {
'@
$text = Replace-Once $text $old.TrimEnd("`r", "`n") $new.TrimEnd("`r", "`n")
New-Item -ItemType Directory -Path $backup | Out-Null
$original = Join-Path $backup 'menu_keys.rs'
try {
    [IO.File]::WriteAllBytes($original, [IO.File]::ReadAllBytes($menu))
    [IO.File]::WriteAllText($menu, $text, [Text.UTF8Encoding]::new($false))
    [IO.File]::WriteAllBytes($helper, [IO.File]::ReadAllBytes((Join-Path $PSScriptRoot 'support/menu_trace.rs')))
    @{ originalMenu = (Hash $original); patchedMenu = (Hash $menu); helper = (Hash $helper) } |
        ConvertTo-Json | Set-Content -LiteralPath (Join-Path $backup 'manifest.json') -Encoding utf8
} catch {
    if (Test-Path -LiteralPath $original) { [IO.File]::WriteAllBytes($menu, [IO.File]::ReadAllBytes($original)) }
    if (Test-Path -LiteralPath $helper) { Remove-Item -LiteralPath $helper }
    if (Test-Path -LiteralPath $original) { Remove-Item -LiteralPath $original }
    if (Test-Path -LiteralPath $backup) { Remove-Item -LiteralPath $backup }
    throw
}
Write-Host 'Overlay applied to frozen export. Set MPC_MENU_TRACE_FILE to an absolute output path before launching the test copy.'
Write-Host 'Dump occurs on normal CRT exit; forced termination loses the in-memory trace. Restore after the probe.'
