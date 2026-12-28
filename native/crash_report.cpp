#include "stdafx.h"
#include "crash_report.h"
#include <atomic>
#include <cstddef>

// The mapping and event remain alive until process exit. No object on the
// exception path requires a heap allocation, a window, a lock or a message pump.
#ifndef CANOPY_CRASH_WAIT_MS
#define CANOPY_CRASH_WAIT_MS 120000
#endif
struct CrashColors { UINT base, panel, raised, text, accent, on_accent, edge; };
struct CrashMessage {
    volatile LONG claimed;
    volatile LONG x, y, has_display, has_colors;
    volatile LONG colors[7];
    wchar_t result[800];
};
static_assert(sizeof(CrashColors) == 28);
static_assert(offsetof(CrashMessage, result) == 48 && sizeof(CrashMessage) == 1648);
static std::atomic<CrashMessage*> report{nullptr};
static_assert(std::atomic<CrashMessage*>::is_always_lock_free);
static HANDLE notify_event;
static std::atomic<HANDLE> helper_process{nullptr};
extern "C" int canopy_crash_alert(LPCWSTR, int, int, int, const CrashColors*);

void canopy_crash_stop() noexcept {
    auto p = report.load(std::memory_order_acquire);
    if (!p || !helper_process) return;
    // The crash path owns state 1. Never wait for a crash alert to close.
    if (InterlockedCompareExchange(&p->claimed, 2, 0) == 0) {
        SetEvent(notify_event);
        WaitForSingleObject(helper_process, 3000);
        CloseHandle(helper_process);
        helper_process = nullptr;
    }
}

namespace {
struct CrashCleanup { ~CrashCleanup() { canopy_crash_stop(); } } crash_cleanup;
}

int canopy_crash_signal(LPCWSTR result) {
    auto p = report.load(std::memory_order_acquire);
    if (!p || !notify_event || !helper_process || !result || InterlockedCompareExchange(&p->claimed, 1, 0)) return IDNO;
    size_t i = 0;
    for (; i + 1 < _countof(p->result) && result[i]; ++i) p->result[i] = result[i];
    p->result[i] = 0;
    if (!SetEvent(notify_event) || WaitForSingleObject(helper_process, CANOPY_CRASH_WAIT_MS) != WAIT_OBJECT_0) {
        TerminateProcess(helper_process, IDNO);
        return IDNO;
    }
    DWORD answer = 0;
    return GetExitCodeProcess(helper_process, &answer) && answer == IDYES ? IDYES : IDNO;
}

void canopy_crash_display(HWND window) {
    auto p = report.load(std::memory_order_acquire);
    RECT rect{};
    if (!p || !window || !GetWindowRect(window, &rect)) return;
    InterlockedExchange(&p->x, rect.left + (rect.right - rect.left) / 2);
    InterlockedExchange(&p->y, rect.top + (rect.bottom - rect.top) / 2);
    InterlockedExchange(&p->has_display, 1);
}

extern "C" void canopy_crash_colors(const CrashColors* colors) {
    auto p = report.load(std::memory_order_acquire);
    if (!p || !colors) return;
    const UINT values[] = { colors->base, colors->panel, colors->raised, colors->text,
                            colors->accent, colors->on_accent, colors->edge };
    for (int i = 0; i < 7; ++i) InterlockedExchange(&p->colors[i], values[i]);
    InterlockedExchange(&p->has_colors, 1);
}

void canopy_crash_check(LPCWSTR args) {
    constexpr wchar_t prefix[] = L"/redux-crash-helper:";
    if (!args || wcsncmp(args, prefix, _countof(prefix) - 1)) return;
    wchar_t* end = nullptr;
    auto mapping = _wcstoui64(args + _countof(prefix) - 1, &end, 10);
    if (!mapping || *end != L',') ExitProcess(1);
    auto event = _wcstoui64(end + 1, &end, 10);
    if (!event || *end != L',') ExitProcess(1);
    auto parent = _wcstoui64(end + 1, &end, 10);
    if (!parent || *end) ExitProcess(1);
    HANDLE m = reinterpret_cast<HANDLE>(mapping), e = reinterpret_cast<HANDLE>(event), p = reinterpret_cast<HANDLE>(parent);
    auto data = static_cast<CrashMessage*>(MapViewOfFile(m, FILE_MAP_READ, 0, 0, sizeof(CrashMessage)));
    if (!data) ExitProcess(1);
    HANDLE handles[] = { e, p };
    DWORD wait = WaitForMultipleObjects(2, handles, FALSE, INFINITE);
    // Prefer notification even if the parent exited before this helper ran.
    bool signaled = wait == WAIT_OBJECT_0 || (wait == WAIT_OBJECT_0 + 1 && WaitForSingleObject(e, 0) == WAIT_OBJECT_0);
    int answer = IDNO;
    if (signaled && data->claimed == 1 && data->result[0] && data->result[_countof(data->result) - 1] == 0) {
        CrashColors colors{ UINT(data->colors[0]), UINT(data->colors[1]), UINT(data->colors[2]),
            UINT(data->colors[3]), UINT(data->colors[4]), UINT(data->colors[5]), UINT(data->colors[6]) };
        answer = canopy_crash_alert(data->result, data->has_display, data->x, data->y, data->has_colors ? &colors : nullptr);
    }
    UnmapViewOfFile(data);
    CloseHandle(m); CloseHandle(e); CloseHandle(p);
    ExitProcess(answer);
}

void canopy_crash_start() noexcept {
    HANDLE mapping = CreateFileMappingW(INVALID_HANDLE_VALUE, nullptr, PAGE_READWRITE, 0, sizeof(CrashMessage), nullptr);
    if (!mapping) return;
    auto data = static_cast<CrashMessage*>(MapViewOfFile(mapping, FILE_MAP_WRITE, 0, 0, sizeof(CrashMessage)));
    HANDLE event = CreateEventW(nullptr, TRUE, FALSE, nullptr), parent = nullptr, child_mapping = nullptr, child_event = nullptr;
    HANDLE self = GetCurrentProcess();
    if (!data || !event || !DuplicateHandle(self, self, self, &parent, SYNCHRONIZE, TRUE, 0) ||
        !DuplicateHandle(self, mapping, self, &child_mapping, FILE_MAP_READ, TRUE, 0) ||
        !DuplicateHandle(self, event, self, &child_event, SYNCHRONIZE, TRUE, 0)) {
        if (data) UnmapViewOfFile(data);
        if (event) CloseHandle(event);
        if (parent) CloseHandle(parent);
        if (child_mapping) CloseHandle(child_mapping);
        if (child_event) CloseHandle(child_event);
        CloseHandle(mapping); return;
    }
    SIZE_T size = 0;
    InitializeProcThreadAttributeList(nullptr, 1, 0, &size);
    auto attr = size ? static_cast<PPROC_THREAD_ATTRIBUTE_LIST>(HeapAlloc(GetProcessHeap(), 0, size)) : nullptr;
    bool initialized = attr && InitializeProcThreadAttributeList(attr, 1, 0, &size);
    HANDLE handles[] = {child_mapping, child_event, parent};
    bool ready = initialized && UpdateProcThreadAttribute(attr, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, handles, sizeof(handles), nullptr, nullptr);
    wchar_t exe[32768]{};
    DWORD len = GetModuleFileNameW(nullptr, exe, _countof(exe));
    wchar_t command[32900]{};
    int command_len = -1;
    if (ready && len && len < _countof(exe)) command_len = swprintf_s(command, _countof(command), L"\"%s\" /redux-crash-helper:%llu,%llu,%llu", exe,
        (unsigned long long)(UINT_PTR)child_mapping, (unsigned long long)(UINT_PTR)child_event, (unsigned long long)(UINT_PTR)parent);
    STARTUPINFOEXW startup{}; startup.StartupInfo.cb = sizeof(startup); startup.lpAttributeList = attr;
    PROCESS_INFORMATION pi{};
    BOOL started = command_len > 0 && CreateProcessW(exe, command, nullptr, nullptr, TRUE,
        EXTENDED_STARTUPINFO_PRESENT, nullptr, nullptr, &startup.StartupInfo, &pi);
    if (initialized) DeleteProcThreadAttributeList(attr);
    if (attr) HeapFree(GetProcessHeap(), 0, attr);
    CloseHandle(mapping); CloseHandle(parent); CloseHandle(child_mapping); CloseHandle(child_event);
    if (!started) { UnmapViewOfFile(data); CloseHandle(event); return; }
    CloseHandle(pi.hThread);
    helper_process = pi.hProcess;
    notify_event = event;
    report.store(data, std::memory_order_release);
}
