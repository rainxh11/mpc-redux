# Called by overlay.ps1. Compile file icons into the player as individual
# RT_GROUP_ICON resources. Negative DefaultIcon numbers name stable resource IDs.
param([string]$Root,[string]$App,[string]$Original,[switch]$Standalone)
$ErrorActionPreference = 'Stop'

function Write-ResourceBytes([string]$Path,[byte[]]$Data) {
    if (!(Test-Path -LiteralPath $Path) -or ![Linq.Enumerable]::SequenceEqual([IO.File]::ReadAllBytes($Path),$Data)) {
        [IO.File]::WriteAllBytes($Path,$Data)
    }
}
function ConvertTo-ApplicationIcon([string]$Source,[string]$Destination) {
    Add-Type -AssemblyName System.Drawing
    $image = [Drawing.Image]::FromFile($Source)
    $stream = [IO.MemoryStream]::new()
    $out = [IO.BinaryWriter]::new($stream)
    try {
        $sizes = 16,20,24,32,40,48,64,96,128,256
        $out.Write([uint16]0)
        $out.Write([uint16]1)
        $out.Write([uint16]$sizes.Count)
        $offset = 6 + 16*$sizes.Count
        $frames = [Collections.Generic.List[byte[]]]::new()
        foreach ($size in $sizes) {
            $frame = [Drawing.Bitmap]::new($size,$size,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
            $drawing = [Drawing.Graphics]::FromImage($frame)
            $png = [IO.MemoryStream]::new()
            try {
                $drawing.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
                $drawing.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
                $drawing.DrawImage($image,0,0,$size,$size)
                $frame.Save($png,[Drawing.Imaging.ImageFormat]::Png)
                $frames.Add($png.ToArray())
                $out.Write([byte]($size % 256))
                $out.Write([byte]($size % 256))
                $out.Write([uint16]0)
                $out.Write([uint16]1)
                $out.Write([uint16]32)
                $out.Write([uint32]$png.Length)
                $out.Write([uint32]$offset)
                $offset += $png.Length
            } finally {
                $drawing.Dispose()
                $frame.Dispose()
                $png.Dispose()
            }
        }
        foreach ($bytes in $frames) { $out.Write($bytes) }
        Write-ResourceBytes $Destination $stream.ToArray()
    } finally {
        $out.Dispose()
        $stream.Dispose()
        $image.Dispose()
    }
}

$logo = "$Root/assets/logo.png"
ConvertTo-ApplicationIcon $logo "$App/res/canopy.ico"
Write-ResourceBytes "$App/res/canopy.png" ([IO.File]::ReadAllBytes($logo))
$icons = "$Root/assets/file_icons"
$dest = "$App/res/file_icons"
New-Item -ItemType Directory -Force -Path $dest | Out-Null
$byName = @{}
$byId = @{}
$rc = [Collections.Generic.List[string]]::new()
$table = [Collections.Generic.List[string]]::new()
foreach ($line in [IO.File]::ReadLines("$Root/native/file-icons.txt")) {
    if ($line.StartsWith('#')) {continue}
    if ($line -notmatch '^(\d+) ([a-z0-9_]+)$') { throw "Invalid icon mapping $line" }
    $id = [int]$Matches[1]
    $name = $Matches[2]
    if ($id -lt 2000 -or $id -gt 32000 -or $byId.ContainsKey($id) -or $byName.ContainsKey($name)) {
        throw "Invalid or duplicate icon mapping $line"
    }
    $byName[$name] = $id
    $byId[$id] = $name
    Write-ResourceBytes "$dest/$name.ico" ([IO.File]::ReadAllBytes("$icons/$name.ico"))
    $rc.Add(('{0} ICON "res\\file_icons\\{1}.ico"' -f $id,$name))
    $table.Add(('    {{L".{0}", {1}}},' -f $name,$id))
}
# Preserve alternate extensions supported by the upstream icon library.
$aliases = [ordered]@{
    '3ga' = '3gp'; awb = 'amr'; dtshd = 'dts'; iflv = 'flv'; ssif = 'm2t'
    mk3d = 'mkv'; qt = 'mov'; pss = 'mpg'; rat = 'ratdvd'; ismv = 'mp4'
    sfd = 'mpg'; eac3 = 'ac3'; m4p = 'mp4'; m4r = 'm4a'
}
foreach ($alias in $aliases.Keys) {
    if (!$byName.ContainsKey($alias)) {
        $table.Add(('    {{L".{0}", {1}}},' -f $alias,$byName[$aliases[$alias]]))
    }
}
foreach ($file in Get-ChildItem -LiteralPath $icons -File -Filter '*.ico') {
    if (!$byName.ContainsKey($file.BaseName)) {throw "Assign an ID to $($file.Name) in native/file-icons.txt"}
}
if ($Standalone) {
    @('101 ICON "res\\canopy.ico"') + $rc.ToArray() |
        Set-Content -LiteralPath "$App/icons.rc" -Encoding ascii
    return
}
$resources = Set-PlayerVersion ([IO.File]::ReadAllText("$Original/res/mplayerc.rc2"))
$resources = $resources.Replace('res\\icon.ico','res\\canopy.ico').Replace('res\\main.png','res\\canopy.png')
$resources = $resources.Replace('res\\logo.1.png','res\\canopy.png')
$resources = $resources.Replace('res\\Icon_41.ico','res\\file_icons\\cda.ico').Replace('res\\Icon_114.ico','res\\file_icons\\ifo.ico').Replace('res\\Icon_116.ico','res\\file_icons\\icon.ico')
if (!$resources.Contains('res\\canopy.ico')) {throw 'Missing main icon resource'}
Write-OverlayFile 'res/mplayerc.rc2' ($resources + [Environment]::NewLine + ($rc -join [Environment]::NewLine) + [Environment]::NewLine)

$source = [IO.File]::ReadAllText("$Original/PPageFormats.cpp")
# Keep registration, autoplay and context menu handlers separate from MPC-BE.
$source = $source.Replace('L"mpc-be64"', 'L"MPC-REDUX"').Replace('L"mpc-be"', 'L"MPC-REDUX"')
$source = $source.Replace('L"MPC-BE"', 'L"MPC-REDUX"').Replace('\\Media\\MPC-BE\\', '\\Media\\MPC-REDUX\\')
$source = $source.Replace('MPCBE.Autorun', 'MPC-REDUX.Autorun').Replace('MPCBEPlay', 'MPC-REDUXPlay')
$first = $source.IndexOf('bool CPPageFormats::IsRegistered(')
$last = $source.IndexOf('static CStringW SystemPath()', $first)
if ($first -lt 0 -or $last -le $first) { throw 'Missing format registration handlers' }
$function = @"
static int CanopyIconId(const CString& ext, filetype_t type)
{
    static const struct { LPCWSTR extension; int id; } icons[] = {
$($table -join [Environment]::NewLine)
    };
    for (const auto& icon : icons) {
        if (!ext.CompareNoCase(icon.extension)) return icon.id;
    }
    if (type == TAudio) return $($byName.default_audio);
    if (type == TPlaylist) return $($byName.playlist);
    return $($byName.default_video);
}

static HKEY FileRegistrationRoot() { return HKEY_LOCAL_MACHINE; }
#include "file_associations.inc"

HRESULT CPPageFormats::RegisterUI()
{
    LPCWSTR uri = SysVersion::IsWin11orLater()
        ? L"ms-settings:defaultapps?registeredAppMachine=MPC-REDUX"
        : L"ms-settings:defaultapps";
    return reinterpret_cast<INT_PTR>(ShellExecuteW(nullptr, L"open", uri, nullptr, nullptr, SW_SHOWNORMAL)) > 32
        ? S_OK : E_FAIL;
}

"@
$source = $source.Substring(0,$first) + $function + $source.Substring($last)
# Windows owns the default choice. The player only publishes available handlers.
$first = $source.IndexOf('BOOL CPPageFormats::SetFileAssociation(')
$last = $source.IndexOf('void GetUnRegisterExts(', $first)
if ($first -lt 0 -or $last -le $first) { throw 'Missing legacy default association code' }
$source = $source.Remove($first, $last - $first).Replace('#include "WindowsUserChoice.h"', '')
$source = $source.Replace('static constexpr auto previousRegistration = L"PreviousRegistration";', '')
Write-OverlayFile 'file_associations.inc' ([IO.File]::ReadAllText("$Root/native/file_associations.inc"))
if ($source.Contains('mpciconlib')) { throw 'Unexpected external icon lookup' }
# Keep the native format handler and the GPUI catalog on the same folder verbs.
$first = $source.IndexOf('if (m_chContextDir.GetCheck() && !ShellExtExists())')
if ($first -lt 0) { throw 'Missing folder action block' }
$key = $source.LastIndexOf('CRegKey key;', $first)
if ($key -lt 0 -or $source.Substring($key, $first - $key).Trim() -ne 'CRegKey key;') {
    throw 'Unexpected registry code before folder actions'
}
$first = $key
$last = $source.IndexOf('SetListItemState(m_list.GetSelectionMark());', $first)
if ($last -lt $first) { throw 'Missing end of folder action block' }
$source = $source.Substring(0,$first) + 'SetPlayerFolderActions(HKEY_CLASSES_ROOT, m_chContextDir.GetCheck() && !ShellExtExists());' + "`n`t" + $source.Substring($last)
$source = $source.Replace('#include "PPageFormats.h"', "#include ""PPageFormats.h""`n#include ""folder_actions.h""")
Write-OverlayFile 'PPageFormats.cpp' $source
