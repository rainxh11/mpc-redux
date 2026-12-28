// Included into the copied DSUtil/Profile.cpp by overlay.ps1.
extern "C" void* mpc_native_profile_open();
extern "C" int mpc_native_profile_enabled();
extern "C" void mpc_native_profile_close(void*);
extern "C" int mpc_native_profile_visit(void*, void*, void (*)(void*, const wchar_t*, const wchar_t*, const wchar_t*));
extern "C" int mpc_native_profile_clear(void*);
extern "C" int mpc_native_profile_set(void*, const wchar_t*, const wchar_t*, const wchar_t*);
extern "C" int mpc_native_profile_flush(void*);

// Preserve registry types during migration. The marker lets the normal typed
// readers distinguish registry DWORDs/binary values from normal INI strings.
void CProfile::ImportReduxRegistry(HKEY key, const CStringW& section)
{
    DWORD values = 0, maxName = 0, maxData = 0, subkeys = 0, maxSubkey = 0;
    if (RegQueryInfoKeyW(key, nullptr, nullptr, nullptr, &subkeys, &maxSubkey, nullptr,
                         &values, &maxName, &maxData, nullptr, nullptr) != ERROR_SUCCESS) return;
    std::vector<wchar_t> name(static_cast<size_t>(maxName) + 2);
    std::vector<BYTE> data(static_cast<size_t>(maxData) + sizeof(wchar_t) * 2);
    for (DWORD i = 0; i < values; ++i) {
        DWORD nameSize = static_cast<DWORD>(name.size()), dataSize = static_cast<DWORD>(data.size()) - 2 * sizeof(wchar_t), type = 0;
        if (RegEnumValueW(key, i, name.data(), &nameSize, nullptr, &type, data.data(), &dataSize) != ERROR_SUCCESS || !nameSize || section.IsEmpty()) continue;
        CStringW value;
        if (type == REG_DWORD && dataSize == sizeof(DWORD)) {
            DWORD n; memcpy(&n, data.data(), sizeof(n)); value.Format(L"@mpc-reg-dword:%u", n);
        } else if (type == REG_QWORD && dataSize == sizeof(ULONGLONG)) {
            ULONGLONG n; memcpy(&n, data.data(), sizeof(n)); value.Format(L"%I64d", static_cast<__int64>(n));
        } else if ((type == REG_SZ || type == REG_EXPAND_SZ) && dataSize % sizeof(wchar_t) == 0) {
            memset(data.data() + dataSize, 0, sizeof(wchar_t) * 2);
            value = reinterpret_cast<const wchar_t*>(data.data());
        } else if (type == REG_BINARY && dataSize) {
            value = L"@mpc-reg-binary:" + BynaryToBase64W(data.data(), dataSize);
        } else continue;
        m_ProfileMap[section][name.data()] = value;
    }
    std::vector<wchar_t> child(static_cast<size_t>(maxSubkey) + 2);
    for (DWORD i = 0; i < subkeys; ++i) {
        DWORD len = static_cast<DWORD>(child.size());
        if (RegEnumKeyExW(key, i, child.data(), &len, nullptr, nullptr, nullptr, nullptr) != ERROR_SUCCESS) continue;
        HKEY sub = nullptr;
        if (RegOpenKeyExW(key, child.data(), 0, KEY_READ, &sub) == ERROR_SUCCESS) {
            ImportReduxRegistry(sub, section.IsEmpty() ? CStringW(child.data()) : section + L"\\" + child.data());
            RegCloseKey(sub);
        }
    }
}

void CProfile::InitRedux()
{
    m_Redux = mpc_native_profile_open();
    if (!m_Redux) return; // portable mode or unreadable config: keep legacy behavior
    using Map = decltype(m_ProfileMap);
    Map persisted;
    if (!mpc_native_profile_visit(m_Redux, &persisted, [](void* context, const wchar_t* section, const wchar_t* key, const wchar_t* value) {
        (*static_cast<Map*>(context))[section][key] = value;
    })) { mpc_native_profile_close(m_Redux); m_Redux = nullptr; return; }
    const CStringW marker(L"__mpc_redux_internal__");
    if (persisted.find(marker) == persisted.end()) {
        // A test override must not import the real user's legacy profile.
        if (!GetEnvironmentVariableW(L"MPC_REDUX_CONFIG_DIR", nullptr, 0)) {
            if (m_hAppRegKey) ImportReduxRegistry(m_hAppRegKey, CStringW());
            else {
                void* redux = m_Redux;
                m_Redux = nullptr;
                InitIni();
                m_Redux = redux;
            }
        }
    }
    if (m_hAppRegKey) { RegCloseKey(m_hAppRegKey); m_hAppRegKey = nullptr; }
    for (const auto& section : persisted) for (const auto& entry : section.second)
        m_ProfileMap[section.first][entry.first] = entry.second;
    m_ProfileMap[marker][L"migrated"] = L"1";
    if (m_IniPath.IsEmpty()) m_IniPath = GetIniUserProfile();
    m_bIniProgDir = false;
    m_bIniFirstInit = true;
    m_bIniNeedFlush = true; // publish the migration marker and imported values
}

bool CProfile::FlushRedux()
{
    if (!mpc_native_profile_clear(m_Redux)) return false;
    for (const auto& section : m_ProfileMap) for (const auto& entry : section.second)
        if (!mpc_native_profile_set(m_Redux, section.first, entry.first, entry.second)) return false;
    return !!mpc_native_profile_flush(m_Redux);
}
