// Exercise the production matcher against user32 on an invisible message-only
// window. Only the calling thread's keyboard state is used.
#include <windows.h>
#include <cstdio>
#include <cstdlib>
#include <vector>
#include "native/player_keys.h"

static int received;

static LRESULT CALLBACK sink(HWND window, UINT msg, WPARAM w, LPARAM l) {
    if (msg == WM_COMMAND && HIWORD(w) == 1) {
        received = LOWORD(w);
        return 0;
    }
    return DefWindowProcW(window, msg, w, l);
}

static void check(bool passed, const char* message) {
    if (!passed) { std::fprintf(stderr, "FAILED: %s\n", message); std::exit(1); }
}

int main() {
    for (int key : {VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN, VK_HOME, VK_END,
                    VK_PRIOR, VK_NEXT, VK_RETURN, VK_ESCAPE, VK_TAB}) {
        check(player_keys::menu_navigation(true, key, 0), "menu owns navigation");
        check(!player_keys::menu_navigation(false, key, 0), "closed menu preserves accelerators");
        check(!player_keys::menu_navigation(true, key, FCONTROL), "control shortcut remains global");
        check(!player_keys::menu_navigation(true, key, FALT), "alt shortcut remains global");
        check(player_keys::menu_navigation(true, key, FSHIFT) == (key == VK_TAB), "only shift tab is local");
    }
    for (int key : {int('S'), VK_F11, VK_F12, VK_MEDIA_PLAY_PAUSE}) {
        check(!player_keys::menu_navigation(true, key, 0), "global key remains available");
    }
    WNDCLASSW cls{};
    cls.lpfnWndProc = sink;
    cls.hInstance = GetModuleHandleW(nullptr);
    cls.lpszClassName = L"MpcShortcutProbe";
    check(RegisterClassW(&cls) != 0, "window class");
    HWND window = CreateWindowExW(0, cls.lpszClassName, L"", 0, 0, 0, 0, 0,
        HWND_MESSAGE, nullptr, cls.hInstance, nullptr);
    check(window != nullptr, "message-only window");
    BYTE initial[256];
    check(GetKeyboardState(initial), "read thread state");
    unsigned count = 0;
    for (int flags = 0; flags < 32; ++flags) {
        std::vector<ACCEL> entries = {
            {BYTE(flags), L'a', 800}, {FVIRTKEY, VK_NUMPAD1, 863},
            {FSHIFT, L'A', 969}, {FALT, L'a', 810}, {FNOINVERT, 0x03bb, 1002},
            {FVIRTKEY, VK_SPACE, 889}, {FVIRTKEY | FSHIFT, VK_SPACE, 890},
            {FVIRTKEY | FCONTROL, VK_PROCESSKEY, 814}
        };
        auto real = entries;
        real.push_back({FVIRTKEY, VK_PROCESSKEY, 889});
        HACCEL table = CreateAcceleratorTableW(real.data(), int(real.size()));
        check(table != nullptr, "Windows accelerator table");
        for (int mods = 0; mods <= 28; mods += 4) {
            BYTE keys[256]{};
            if (mods & FALT) keys[VK_MENU] = 0x80;
            if (mods & FCONTROL) keys[VK_CONTROL] = 0x80;
            if (mods & FSHIFT) keys[VK_SHIFT] = 0x80;
            check(SetKeyboardState(keys), "set thread state");
            for (UINT kind : {WM_CHAR, WM_SYSCHAR, WM_KEYDOWN, WM_SYSKEYDOWN}) {
                for (int key : {97, 65, 0x03bb, VK_PROCESSKEY, VK_SPACE, 0x60}) {
                    MSG msg{window, kind, WPARAM(key), 1 | ((mods & FALT) ? 1 << 29 : 0)};
                    received = 0;
                    TranslateAcceleratorW(window, table, &msg);
                    const int result = player_keys::resolve(entries, key, mods,
                        kind == WM_CHAR || kind == WM_SYSCHAR);
                    if (result != received) {
                        std::fprintf(stderr, "flags=%x mods=%x msg=%x key=%x got=%d expected=%d\n",
                            flags, mods, kind, key, result, received);
                        return 1;
                    }
                    ++count;
                }
            }
        }
        DestroyAcceleratorTable(table);
    }
    check(SetKeyboardState(initial), "restore thread state");
    DestroyWindow(window);
    player_keys::Presses pressed;
    constexpr LPARAM enter = 0x001c0001, keypad = 0x011c0001, space = 0x00390001;
    player_keys::Presses menuPressed;
    menuPressed.down(enter, true);
    check(menuPressed.handled(enter), "menu character remains local after panel change");
    check(menuPressed.release(enter) && !menuPressed.handled(enter), "menu release clears local character state");
    pressed.down(enter, true);
    pressed.down(keypad, false);
    pressed.down(space, true);
    check(pressed.handled(enter) && !pressed.handled(keypad), "extended key independent");
    check(pressed.release(enter) && !pressed.release(enter), "consume matching release once");
    check(pressed.handled(space), "unrelated release leaves shortcut intact");
    pressed.down(space | (1 << 30), true);
    check(pressed.release(space), "release after repeat");
    pressed.down(space, true);
    pressed.reset();
    check(!pressed.handled(space) && !pressed.release(space), "focus loss clears consumed keys");
    std::printf("%u Windows accelerator comparisons and press lifecycle checks passed.\n", count);
}
