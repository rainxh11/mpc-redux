// Startup and graph worker threads need synchronous answers. Run a single
// GPUI alert in this executable without reentering the player's event loop.
#include "stdafx.h"
#include "alerts.h"
#include <vector>

// Matches the repr(C) RGB snapshot in src/alerts.rs.
struct AlertColors {
    UINT base, panel, raised, text, accent, on_accent, edge;
};
static_assert(sizeof(AlertColors) == 28);

extern "C" int canopy_alert_colors(AlertColors*);
extern "C" int canopy_alert(UINT_PTR, LPCWSTR, LPCWSTR, UINT, const AlertColors*);
extern HWND canopy_player_window();

namespace {
struct Question {
    HWND owner;
    UINT flags;
    BOOL has_colors;
    AlertColors colors;
    wchar_t title[1024];
    wchar_t body[65536];
};

int fallback(UINT flags) {
    switch (flags & MB_TYPEMASK) {
        case MB_OK: return IDOK;
        case MB_YESNO: return IDNO;
        case MB_ABORTRETRYIGNORE: return IDABORT;
        default: return IDCANCEL;
    }
}

// Inherit only a read-only handle to this question.
struct Attributes {
    std::vector<BYTE> bytes;
    PPROC_THREAD_ATTRIBUTE_LIST list = nullptr;
    bool init(HANDLE* input) {
        SIZE_T size = 0;
        InitializeProcThreadAttributeList(nullptr, 1, 0, &size);
        if (!size) return false;
        bytes.resize(size);
        auto value = reinterpret_cast<PPROC_THREAD_ATTRIBUTE_LIST>(bytes.data());
        if (!InitializeProcThreadAttributeList(value, 1, 0, &size)) return false;
        list = value;
        return !!UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
            input, sizeof(HANDLE), nullptr, nullptr);
    }
    ~Attributes() { if (list) DeleteProcThreadAttributeList(list); }
};

HWND local_root(HWND hwnd) {
    DWORD pid = 0;
    if (!hwnd || !GetWindowThreadProcessId(hwnd, &pid) || pid != GetCurrentProcessId()) return nullptr;
    return GetAncestor(hwnd, GA_ROOT);
}
}

int canopy_message(HWND parent, LPCWSTR body, LPCWSTR title, UINT flags) {
    HWND owner = local_root(GetForegroundWindow());
    if (!owner) owner = local_root(canopy_player_window());
    if (!owner) owner = local_root(parent);
    const int cancel = fallback(flags);
    CHandle source(CreateFileMappingW(INVALID_HANDLE_VALUE, nullptr, PAGE_READWRITE, 0, sizeof(Question), nullptr));
    if (!source) return cancel;
    auto question = static_cast<Question*>(MapViewOfFile(source, FILE_MAP_WRITE, 0, 0, sizeof(Question)));
    if (!question) return cancel;
    question->owner = owner;
    question->flags = flags;
    question->has_colors = canopy_alert_colors(&question->colors);
    wcsncpy_s(question->title, title ? title : L"", _TRUNCATE);
    wcsncpy_s(question->body, body ? body : L"", _TRUNCATE);
    UnmapViewOfFile(question);
    HANDLE handle = nullptr;
    if (!DuplicateHandle(GetCurrentProcess(), source, GetCurrentProcess(), &handle, FILE_MAP_READ, TRUE, 0)) return cancel;
    CHandle input(handle);
    Attributes attr;
    if (!attr.init(&handle)) return cancel;
    wchar_t exe[32768]{};
    DWORD length = GetModuleFileNameW(nullptr, exe, _countof(exe));
    if (!length || length >= _countof(exe)) return cancel;
    CStringW command;
    command.Format(L"\"%s\" /redux-alert:%Iu", exe, reinterpret_cast<UINT_PTR>(handle));
    STARTUPINFOEXW startup{};
    startup.StartupInfo.cb = sizeof(startup);
    startup.lpAttributeList = attr.list;
    PROCESS_INFORMATION pi{};
    BOOL started = CreateProcessW(exe, command.GetBuffer(), nullptr, nullptr, TRUE, EXTENDED_STARTUPINFO_PRESENT,
        nullptr, nullptr, &startup.StartupInfo, &pi);
    command.ReleaseBuffer();
    if (!started) return cancel;
    CHandle process(pi.hProcess), thread(pi.hThread);
    const bool modal = owner && GetWindowThreadProcessId(owner, nullptr) == GetCurrentThreadId() && IsWindowEnabled(owner);
    if (modal) EnableWindow(owner, FALSE);
    // Service synchronous owner requests while the modal command is pending.
    while (MsgWaitForMultipleObjects(1, &pi.hProcess, FALSE, INFINITE, QS_SENDMESSAGE) == WAIT_OBJECT_0 + 1) {
        MSG msg;
        PeekMessageW(&msg, nullptr, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
    }
    if (modal && local_root(owner)) {
        EnableWindow(owner, TRUE);
        SetForegroundWindow(owner);
    }
    DWORD code = 0;
    return GetExitCodeProcess(process, &code) && code >= IDOK && code <= IDCONTINUE ? int(code) : cancel;
}

void canopy_check_alert(LPCWSTR args) {
    constexpr wchar_t prefix[] = L"/redux-alert:";
    if (!args || wcsncmp(args, prefix, _countof(prefix)-1)) return;
    wchar_t* end = nullptr;
    const auto value = _wcstoui64(args + _countof(prefix)-1, &end, 10);
    if (!value || *end) ExitProcess(IDCANCEL);
    auto question = static_cast<const Question*>(MapViewOfFile(reinterpret_cast<HANDLE>(value),
        FILE_MAP_READ, 0, 0, sizeof(Question)));
    if (!question || question->title[_countof(question->title)-1] || question->body[_countof(question->body)-1])
        ExitProcess(IDCANCEL);
    int code = canopy_alert(reinterpret_cast<UINT_PTR>(question->owner), question->title,
        question->body, question->flags, question->has_colors ? &question->colors : nullptr);
    UnmapViewOfFile(question);
    ExitProcess(code);
}
