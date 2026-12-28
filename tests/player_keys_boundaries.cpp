// Differential coverage for MPC-BE 1.9.3 Misc.cpp's first-Space IME alias
// and virtual media/keypad accelerators. No injected or physical input.
#include <windows.h>
#include <cstdio>
#include <vector>
#include "native/player_keys.h"

static int received;
static LRESULT CALLBACK sink(HWND hwnd, UINT message, WPARAM w, LPARAM l) {
    if (message == WM_COMMAND && HIWORD(w) == 1) { received = LOWORD(w); return 0; }
    return DefWindowProcW(hwnd, message, w, l);
}

int main() {
    WNDCLASSW wc{};
    wc.lpfnWndProc = sink;
    wc.hInstance = GetModuleHandleW(nullptr);
    wc.lpszClassName = L"MpcAcceleratorBoundaryProbe";
    if (!RegisterClassW(&wc)) return 1;
    HWND hwnd = CreateWindowExW(0, wc.lpszClassName, L"", 0, 0, 0, 0, 0, HWND_MESSAGE, nullptr, wc.hInstance, nullptr);
    if (!hwnd) return 2;
    BYTE saved[256];
    if (!GetKeyboardState(saved)) return 3;
    unsigned comparisons = 0, matches = 0;
    bool ok = true;
    // First Space governs the sole alias, including when a later Space has
    // different modifiers. Explicit PROCESSKEY entries precede that alias.
    const std::vector<std::vector<ACCEL>> cases = {
        {{FVIRTKEY | FSHIFT, VK_SPACE, 101}, {FVIRTKEY, VK_SPACE, 102}},
        {{FVIRTKEY, VK_SPACE, 102}, {FVIRTKEY | FSHIFT, VK_SPACE, 101}},
        {{FVIRTKEY | FCONTROL, VK_PROCESSKEY, 103}, {FVIRTKEY, VK_SPACE, 102}},
        {{FVIRTKEY, VK_SPACE, 102}, {FVIRTKEY, VK_PROCESSKEY, 104}},
        {{FVIRTKEY | FALT, VK_SPACE, 105}},
        {{FVIRTKEY, VK_MEDIA_NEXT_TRACK, 106}, {FVIRTKEY | FCONTROL, VK_MEDIA_PLAY_PAUSE, 107},
         {FVIRTKEY, VK_NUMPAD0, 108}, {FVIRTKEY | FSHIFT, VK_NUMPAD1, 109},
         {FVIRTKEY, VK_DIVIDE, 110}, {FVIRTKEY, VK_DECIMAL, 111}}
    };
    for (size_t i = 0; i < cases.size() && ok; ++i) {
        auto tableEntries = cases[i];
        // Reproduce the exact MPC-BE 1.9.3 HandlerForCreateAcceleratorTable
        // input transformation, then use user32 as the independent oracle.
        for (const auto &entry : cases[i]) {
            if (entry.key == VK_SPACE) {
                ACCEL alias = entry; alias.key = VK_PROCESSKEY;
                tableEntries.push_back(alias); break;
            }
        }
        HACCEL table = CreateAcceleratorTableW(tableEntries.data(), int(tableEntries.size()));
        if (!table) { ok = false; break; }
        for (int mods = 0; mods <= 28 && ok; mods += 4) {
            BYTE state[256]{};
            if (mods & FSHIFT) state[VK_SHIFT] = 0x80;
            if (mods & FCONTROL) state[VK_CONTROL] = 0x80;
            if (mods & FALT) state[VK_MENU] = 0x80;
            if (!SetKeyboardState(state)) { ok = false; break; }
            for (UINT kind : {WM_KEYDOWN, WM_SYSKEYDOWN}) {
                for (int key : {VK_PROCESSKEY, VK_SPACE, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE,
                                VK_MEDIA_STOP, VK_NUMPAD0, VK_NUMPAD1, VK_DIVIDE, VK_DECIMAL}) {
                    MSG msg{hwnd, kind, WPARAM(key), LPARAM(1 | ((mods & FALT) ? 1 << 29 : 0))};
                    received = 0;
                    TranslateAcceleratorW(hwnd, table, &msg);
                    int actual = player_keys::resolve(cases[i], key, mods, false);
                    ++comparisons;
                    if (received) ++matches;
                    if (actual != received) {
                        std::fprintf(stderr, "case=%zu mods=%x message=%x key=%x actual=%d windows=%d\n", i, mods, kind, key, actual, received);
                        ok = false; break;
                    }
                }
                if (!ok) break;
            }
        }
        DestroyAcceleratorTable(table);
    }
    if (!SetKeyboardState(saved)) ok = false;
    DestroyWindow(hwnd);
    UnregisterClassW(wc.lpszClassName, wc.hInstance);
    if (!ok || matches == 0) return 4;
    std::printf("%u IME alias, keypad and media accelerator comparisons passed (%u matched).\n", comparisons, matches);
    return 0;
}
