param([string]$Root, [string]$Source)
$original = Join-Path $Root 'MPC-BE-1.9.3/src/DSUtil'
$target = Join-Path $Source 'src/DSUtil'
if ((Resolve-Path $original).Path -eq (Resolve-Path $target).Path) { throw 'Build in a copy of the upstream archive.' }
function Write-ReduxProfileFile([string]$Name, [string]$Contents) {
    $path = Join-Path $target $Name
    if (!(Test-Path -LiteralPath $path) -or [IO.File]::ReadAllText($path) -cne $Contents) {
        [IO.File]::WriteAllText($path, $Contents, [Text.UTF8Encoding]::new($true))
    }
}
$header = [IO.File]::ReadAllText("$original/Profile.h")
if ([regex]::Matches($header, 'CProfile\(\);').Count -ne 1 -or !$header.Contains('void InitIni();')) { throw 'Unexpected CProfile header' }
$header = $header.Replace('CProfile();', "CProfile();`n`t~CProfile();`n`tbool UsesRedux() const { return m_Redux != nullptr; }`n`tbool SaveRedux() { if (!m_Redux) return false; m_bIniNeedFlush = true; Flush(true); return !m_bIniNeedFlush; }")
$header = $header.Replace('void InitIni();', "void InitIni();`n`tvoid* m_Redux = nullptr;`n`tvoid InitRedux();`n`tvoid ImportReduxRegistry(HKEY, const CStringW&);`n`tbool FlushRedux();")
Write-ReduxProfileFile 'Profile.h' $header
Write-ReduxProfileFile 'native_profile.inc' ([IO.File]::ReadAllText("$Root/native/native_profile.inc"))
$body = [IO.File]::ReadAllText("$original/Profile.cpp")
$include = @'
#include "native_profile.inc"
static bool ReduxDword(const CStringW& s, DWORD& value)
{
    if (s.Left(15) != L"@mpc-reg-dword:") return false;
    wchar_t* end = nullptr;
    unsigned long n = wcstoul(s.GetString() + 15, &end, 10);
    if (!end || *end) return false;
    value = static_cast<DWORD>(n);
    return true;
}
CProfile::~CProfile() { if (m_Redux) mpc_native_profile_close(m_Redux); }

'@
if ([regex]::Matches($body, '// CProfile').Count -ne 1) { throw 'Missing CProfile insertion point' }
$body = $body.Replace('// CProfile', $include + '// CProfile')
$match = [regex]::Match($body, '(?s)CProfile::CProfile\(\)\s*\{.*?\r?\n\}')
if (!$match.Success -or !$match.Value.Contains('OpenRegistryKey();')) { throw 'Unexpected CProfile constructor' }
$ctor = $match.Value.Replace('return;', 'InitRedux(); return;').Replace('OpenRegistryKey();', 'OpenRegistryKey(); InitRedux();')
$body = $body.Remove($match.Index, $match.Length).Insert($match.Index, $ctor)
$registryCreate = 'lResult = RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\MPC-BE", 0, nullptr, 0, KEY_READ, nullptr, &m_hAppRegKey, &dwDisposition);'
if (!$body.Contains($registryCreate)) { throw 'Missing CProfile registry opening' }
$body = $body.Replace($registryCreate, 'lResult = mpc_native_profile_enabled() ? RegOpenKeyExW(HKEY_CURRENT_USER, L"Software\\MPC-BE", 0, KEY_READ, &m_hAppRegKey) : RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\MPC-BE", 0, nullptr, 0, KEY_READ, nullptr, &m_hAppRegKey, &dwDisposition);')
$body = [regex]::Replace($body, '(void CProfile::InitIni\(\)\s*\{)', '$1' + "`n`tif (m_Redux) return;")
$body = [regex]::Replace($body, '(bool CProfile::StoreSettingsTo\(const SettingsLocation newLocation\)\s*\{)', '$1' + "`n`tif (m_Redux) return false;")
$body = $body.Replace('ret = StrToInt32(it2->second, value);', 'DWORD n; ret = ReduxDword(it2->second, n) ? (value = static_cast<int>(n), true) : StrToInt32(it2->second, value);')
$body = $body.Replace('ret = StrToUInt32(it2->second, value);', 'DWORD n; ret = ReduxDword(it2->second, n) ? (value = n, true) : StrToUInt32(it2->second, value);')
$body = $body.Replace('ret = StrHexToUInt32(it2->second, value);', 'DWORD n; ret = ReduxDword(it2->second, n) ? (value = n, true) : StrHexToUInt32(it2->second, value);')
$body = $body.Replace('nbytes = Base64ToBynary(valueStr, ppdata);', 'if (valueStr.Left(16) == L"@mpc-reg-binary:") valueStr = valueStr.Mid(16);' + "`n`t`t" + 'nbytes = Base64ToBynary(valueStr, ppdata);')
$body = $body.Replace('if (valueStr.IsEmpty()) {', 'if (valueStr.Left(16) == L"@mpc-reg-binary:") { nbytes = Base64ToBynary(valueStr.Mid(16), ppdata); return nbytes != 0; }' + "`n`t`t" + 'if (valueStr.IsEmpty()) {')
$body = [regex]::Replace($body, '(void CProfile::Flush\(bool bForce\)\s*\{)', '$1' + "`n`tif (m_Redux) { std::lock_guard<std::recursive_mutex> lock(m_Mutex); if (bForce || m_bIniNeedFlush) { if (FlushRedux()) m_bIniNeedFlush = false; } return; }")
$body = [regex]::Replace($body, '(void CProfile::Clear\(\)\s*\{)', '$1' + "`n`tif (m_Redux) { std::lock_guard<std::recursive_mutex> lock(m_Mutex); m_ProfileMap.clear(); m_ProfileMap[L`"__mpc_redux_internal__`"] [L`"migrated`"] = L`"1`"; m_bIniNeedFlush = true; Flush(true); return; }")
foreach ($needle in 'if (m_Redux) return false;', 'if (m_Redux) { std::lock_guard', 'ReduxDword(it2->second', '@mpc-reg-binary:') {
    if (!$body.Contains($needle)) { throw "Missing CProfile patch: $needle" }
}
Write-ReduxProfileFile 'Profile.cpp' $body
