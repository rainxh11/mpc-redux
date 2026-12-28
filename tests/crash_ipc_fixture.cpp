// Headless fixture linked against the real native/crash_report.cpp.
#include <windows.h>
#include <cwchar>
#include <cstdlib>
#include "crash_report.h"

static bool path(wchar_t* out, size_t count, const wchar_t* name) {
    wchar_t dir[30000]{};
    DWORD n = GetEnvironmentVariableW(L"MPC_CRASH_TEST_DIR", dir, _countof(dir));
    return n && n < _countof(dir) && swprintf_s(out, count, L"%s\\%s", dir, name) > 0;
}

static bool write_file(const wchar_t* name, const void* data, DWORD size) {
    wchar_t file[30100]{};
    if (!path(file, _countof(file), name)) return false;
    HANDLE h = CreateFileW(file, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_DELETE, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h == INVALID_HANDLE_VALUE) return false;
    DWORD written = 0;
    bool ok = WriteFile(h, data, size, &written, nullptr) && written == size;
    CloseHandle(h);
    return ok;
}

static bool exists(const wchar_t* name) {
    wchar_t file[30100]{};
    return path(file, _countof(file), name) && GetFileAttributesW(file) != INVALID_FILE_ATTRIBUTES;
}

static DWORD WINAPI signal_thread(void* result) {
    return DWORD(canopy_crash_signal(static_cast<LPCWSTR>(result)));
}

struct CrashColors;
extern "C" int canopy_crash_alert(LPCWSTR result, int has_display, int, int, const CrashColors* colors) {
    wchar_t slow[2]{};
    if (GetEnvironmentVariableW(L"MPC_CRASH_TEST_SLOW", slow, _countof(slow)) == 1 && slow[0] == L'1') {
        DWORD marker = 1;
        if (!write_file(L"callback-enter", &marker, sizeof(marker))) return 1;
        Sleep(1500);
    }
    DWORD header[2] = {DWORD(has_display), colors ? 1u : 0u};
    wchar_t file[30100]{};
    if (!path(file, _countof(file), L"callback")) return 1;
    HANDLE h = CreateFileW(file, GENERIC_WRITE, FILE_SHARE_READ, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h == INVALID_HANDLE_VALUE) return 1;
    DWORD n = 0;
    BOOL ok = WriteFile(h, header, sizeof(header), &n, nullptr) && n == sizeof(header);
    DWORD bytes = DWORD(wcslen(result) * sizeof(wchar_t));
    ok = ok && WriteFile(h, result, bytes, &n, nullptr) && n == bytes;
    CloseHandle(h);
    if (!ok) return IDCANCEL;
    wchar_t answer[2]{};
    DWORD nanswer = GetEnvironmentVariableW(L"MPC_CRASH_TEST_ANSWER", answer, _countof(answer));
    if (nanswer == 1 && answer[0] == L'n') return IDNO;
    if (nanswer == 1 && answer[0] == L'o') return IDOK;
    return IDYES;
}

int wmain(int argc, wchar_t** argv) {
    if (argc != 2) return 10;
    if (!wcscmp(argv[1], L"uninitialized")) return canopy_crash_signal(L"ignored") == IDNO ? 0 : 21;
    if (wcsncmp(argv[1], L"/redux-crash-helper:", 20) == 0) {
        DWORD pid = GetCurrentProcessId();
        if (!write_file(L"helper-pid", &pid, sizeof(pid))) return 11;
        wchar_t delay[2]{};
        if (GetEnvironmentVariableW(L"MPC_CRASH_TEST_DELAY", delay, _countof(delay)) == 1) {
            if (delay[0] == L'1') Sleep(400);
            if (delay[0] == L'2') Sleep(1800);
        }
        canopy_crash_check(argv[1]);
        return 12;
    }
    canopy_crash_start();
    for (int i = 0; i < 400 && !exists(L"helper-pid"); ++i) Sleep(10);
    if (!exists(L"helper-pid")) return 13;
    if (wcscmp(argv[1], L"normal") == 0) ExitProcess(0); // Exercise parent death without CRT cleanup.
    if (wcscmp(argv[1], L"stop") == 0) {
        wchar_t file[30100]{};
        if (!path(file, _countof(file), L"helper-pid")) return 16;
        HANDLE f = CreateFileW(file, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
        DWORD pid = 0, count = 0;
        if (f == INVALID_HANDLE_VALUE || !ReadFile(f, &pid, sizeof(pid), &count, nullptr) || count != sizeof(pid)) return 17;
        CloseHandle(f);
        HANDLE child = OpenProcess(SYNCHRONIZE, FALSE, pid);
        canopy_crash_stop();
        if (child) {
            DWORD state = WaitForSingleObject(child, 0);
            CloseHandle(child);
            if (state != WAIT_OBJECT_0) return 18;
        }
        return 0;
    }
    if (wcscmp(argv[1], L"notify") && wcscmp(argv[1], L"no") && wcscmp(argv[1], L"ok") && wcscmp(argv[1], L"timeout") && wcscmp(argv[1], L"delayed") && wcscmp(argv[1], L"delayed-timeout") && wcscmp(argv[1], L"claimed")) return 14;
    wchar_t result[901];
    for (int i = 0; i < 900; ++i) result[i] = L'x';
    result[900] = 0;
    if (!wcscmp(argv[1], L"claimed")) {
        HANDLE thread = CreateThread(nullptr, 0, signal_thread, result, 0, nullptr);
        if (!thread) return 23;
        for (int i = 0; i < 400 && !exists(L"callback-enter"); ++i) Sleep(10);
        if (!exists(L"callback-enter")) return 19;
        ULONGLONG begin = GetTickCount64();
        canopy_crash_stop();
        if (GetTickCount64() - begin >= 800) return 20;
        if (WaitForSingleObject(thread, 4000) != WAIT_OBJECT_0) return 24;
        DWORD answer = 0;
        if (!GetExitCodeThread(thread, &answer) || answer != IDNO) return 25;
        CloseHandle(thread);
        return 0;
    }
    int answer = canopy_crash_signal(result);
    int expected = (!wcscmp(argv[1], L"notify") || !wcscmp(argv[1], L"delayed")) ? IDYES : IDNO;
    if (answer != expected || canopy_crash_signal(L"second signal must be ignored") != IDNO) return 22;
    if (!wcscmp(argv[1], L"notify")) {
        for (int i = 0; i < 400 && !exists(L"callback"); ++i) Sleep(10);
        if (!exists(L"callback")) return 15;
    }
    return 0;
}
