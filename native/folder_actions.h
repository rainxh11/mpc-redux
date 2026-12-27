#pragma once

// Use the same identity as the player's file associations. Never remove
// another installation's command when turning the folder menu off.
inline bool SetFolderAction(HKEY classes, bool enabled, LPCWSTR verb,
                            LPCWSTR label, LPCWSTR command, LPCWSTR icon)
{
    const CString path = CString(L"Directory\\shell\\MPC-REDUX.") + verb;
    ATL::CRegKey action, handler;
    if (enabled) {
        return action.Create(classes, path) == ERROR_SUCCESS
            && action.SetStringValue(nullptr, label) == ERROR_SUCCESS
            && action.SetStringValue(L"Icon", icon) == ERROR_SUCCESS
            && handler.Create(action, L"command") == ERROR_SUCCESS
            && handler.SetStringValue(nullptr, command) == ERROR_SUCCESS;
    }

    const auto status = handler.Open(classes, path + L"\\command", KEY_READ);
    if (status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND) return true;
    if (status != ERROR_SUCCESS) return false;
    ULONG length = lstrlenW(command) + 1;
    std::vector<wchar_t> current(length);
    const auto read = handler.QueryStringValue(nullptr, current.data(), &length);
    if (read == ERROR_MORE_DATA) return true; // Longer command belongs to another copy.
    if (read != ERROR_SUCCESS) return false;
    if (length != current.size() || _wcsicmp(current.data(), command) != 0) return true;
    handler.Close();
    return RegDeleteTreeW(classes, path) == ERROR_SUCCESS;
}

inline bool SetPlayerFolderActions(HKEY classes, bool enabled)
{
    const CString icon = L"\"" + GetProgramPath() + L"\",0";
    const bool play = SetFolderAction(classes, enabled, L"play", ResStr(IDS_OPEN_WITH_MPC),
                                      CPPageFormats::GetOpenCommand(), icon);
    const bool enqueue = SetFolderAction(classes, enabled, L"enqueue", ResStr(IDS_ADD_TO_PLAYLIST),
                                         CPPageFormats::GetEnqueueCommand(), icon);
    return play && enqueue;
}
