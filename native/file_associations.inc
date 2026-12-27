// Included by the generated PPageFormats.cpp and the isolated registry test.
// Write only our machine registration. Windows handles the user's default.
namespace {
const CString classesPath = L"Software\\Classes\\";
const CString associationsPath = CString(registeredKey) + L"\\FileAssociations";
constexpr auto appsPath = L"Software\\RegisteredApplications";

bool validExtension(const CString& ext) {
    return ext.GetLength() > 1 && ext[0] == L'.'
        && ext.Mid(1).FindOneOf(L".\\/:*?\"<>| \r\n\t") < 0;
}

bool missingKey(LSTATUS status) {
    return status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND;
}

bool removeTree(HKEY root, LPCWSTR path) {
    const auto status = RegDeleteTreeW(root, path);
    return status == ERROR_SUCCESS || missingKey(status);
}

bool removeValue(HKEY root, LPCWSTR path, LPCWSTR name) {
    const auto status = RegDeleteKeyValueW(root, path, name);
    return status == ERROR_SUCCESS || missingKey(status);
}

LSTATUS matchesValue(HKEY root, LPCWSTR path, LPCWSTR name, const CString& expected) {
    // An executable on a different drive can have a command of identical length.
    std::vector<wchar_t> value(expected.GetLength() + 1);
    DWORD bytes = static_cast<DWORD>(value.size() * sizeof(wchar_t));
    auto status = RegGetValueW(root, path, name, RRF_RT_REG_SZ, nullptr, value.data(), &bytes);
    if (status == ERROR_MORE_DATA) return ERROR_NOT_OWNER;
    if (status != ERROR_SUCCESS) return status;
    return bytes == value.size() * sizeof(wchar_t) && !expected.CompareNoCase(value.data())
        ? ERROR_SUCCESS : ERROR_NOT_OWNER;
}

CString applicationIcon() {
    return L"\"" + GetProgramPath() + L"\",0";
}

bool removeUnusedRegistration(HKEY root) {
    ATL::CRegKey mappings;
    const auto status = mappings.Open(root, associationsPath, KEY_READ);
    if (missingKey(status)) return true;
    if (status != ERROR_SUCCESS) return false;
    DWORD count = 0;
    if (RegQueryInfoKeyW(mappings, nullptr, nullptr, nullptr, nullptr, nullptr, nullptr,
                         &count, nullptr, nullptr, nullptr, nullptr) != ERROR_SUCCESS) return false;
    if (count || matchesValue(root, registeredKey, L"ApplicationIcon", applicationIcon()) != ERROR_SUCCESS
              || matchesValue(root, appsPath, registeredAppName, registeredKey) != ERROR_SUCCESS) return true;
    mappings.Close();
    return removeValue(root, appsPath, registeredAppName) && removeTree(root, registeredKey);
}
}

bool CPPageFormats::RegisterApp() {
    const auto root = FileRegistrationRoot();
    ATL::CRegKey app, apps;
    return app.Create(root, registeredKey) == ERROR_SUCCESS
        && app.SetStringValue(L"ApplicationDescription", ResStr(IDS_APP_DESCRIPTION)) == ERROR_SUCCESS
        && app.SetStringValue(L"ApplicationIcon", applicationIcon()) == ERROR_SUCCESS
        && app.SetStringValue(L"ApplicationName", registeredAppName) == ERROR_SUCCESS
        && apps.Create(root, appsPath) == ERROR_SUCCESS
        && apps.SetStringValue(registeredAppName, registeredKey) == ERROR_SUCCESS;
}

bool CPPageFormats::IsRegistered(CString ext, bool) {
    if (!validExtension(ext)) return false;
    const auto root = FileRegistrationRoot();
    const CString id = PROGID + ext;
    return matchesValue(root, associationsPath, ext, id) == ERROR_SUCCESS
        && matchesValue(root, classesPath + id + L"\\shell\\open\\command", nullptr, GetOpenCommand()) == ERROR_SUCCESS;
}

bool CPPageFormats::RegisterExt(CString ext, CString label, filetype_t filetype, bool context, bool icons) {
    if (!validExtension(ext)) return false;
    const auto root = FileRegistrationRoot();
    const CString id = PROGID + ext;
    const CString path = classesPath + id;
    ATL::CRegKey type, open, command, candidates, mappings;
    context = context && !ShellExtExists();
    if (type.Create(root, path) != ERROR_SUCCESS ||
        type.SetStringValue(nullptr, label) != ERROR_SUCCESS ||
        open.Create(type, L"shell\\open") != ERROR_SUCCESS ||
        open.SetStringValue(nullptr, context ? ResStr(IDS_OPEN_WITH_MPC) : CString()) != ERROR_SUCCESS ||
        command.Create(open, L"command") != ERROR_SUCCESS ||
        command.SetStringValue(nullptr, GetOpenCommand()) != ERROR_SUCCESS) return false;

    if (context) {
        ATL::CRegKey enqueue, add;
        if (open.SetStringValue(L"Icon", applicationIcon()) != ERROR_SUCCESS ||
            enqueue.Create(type, L"shell\\enqueue") != ERROR_SUCCESS ||
            enqueue.SetStringValue(nullptr, ResStr(IDS_ADD_TO_PLAYLIST)) != ERROR_SUCCESS ||
            enqueue.SetStringValue(L"Icon", applicationIcon()) != ERROR_SUCCESS ||
            add.Create(enqueue, L"command") != ERROR_SUCCESS ||
            add.SetStringValue(nullptr, GetEnqueueCommand()) != ERROR_SUCCESS) return false;
    } else if (!removeTree(type, L"shell\\enqueue") || !removeValue(type, L"shell\\open", L"Icon")) {
        return false;
    }
    if (icons) {
        CString icon;
        icon.Format(L"\"%s\",-%d", GetProgramPath().GetString(), CanopyIconId(ext, filetype));
        ATL::CRegKey key;
        if (key.Create(type, L"DefaultIcon") != ERROR_SUCCESS ||
            key.SetStringValue(nullptr, icon) != ERROR_SUCCESS) return false;
    } else if (!removeTree(type, L"DefaultIcon")) {
        return false;
    }
    return candidates.Create(root, classesPath + ext + L"\\OpenWithProgids") == ERROR_SUCCESS
        && candidates.SetStringValue(id, L"") == ERROR_SUCCESS
        && mappings.Create(root, associationsPath) == ERROR_SUCCESS
        && mappings.SetStringValue(ext, id) == ERROR_SUCCESS;
}

bool CPPageFormats::UnRegisterExt(CString ext) {
    if (!validExtension(ext)) return false;
    const auto root = FileRegistrationRoot();
    const CString id = PROGID + ext;
    const CString path = classesPath + id;
    const auto owner = matchesValue(root, path + L"\\shell\\open\\command", nullptr, GetOpenCommand());
    if (missingKey(owner) || owner == ERROR_NOT_OWNER) return true;
    if (owner != ERROR_SUCCESS) return false;
    const auto mapping = matchesValue(root, associationsPath, ext, id);
    if (mapping == ERROR_SUCCESS && !removeValue(root, associationsPath, ext)) return false;
    if (mapping != ERROR_SUCCESS && !missingKey(mapping) && mapping != ERROR_NOT_OWNER) return false;
    return removeValue(root, classesPath + ext + L"\\OpenWithProgids", id)
        && removeTree(root, path) && removeUnusedRegistration(root);
}
