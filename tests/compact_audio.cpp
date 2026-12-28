// scripts/check-compact-audio.ps1 supplies the current host and catalog helpers.
// Use real window/client rectangles. No graph, media, profile or visible window.
#define NOMINMAX
#include <Windows.h>
#include <atltypes.h>
#include <algorithm>
#include <cstdio>
#include <string>

using CString = std::wstring;
enum { STARTUPWND_REMLAST = 1, STARTUPWND_SPECIFIED = 2,
       PLAYBACKWND_FITSCREEN = 2, PLAYBACKWND_FITSCREENLARGER = 3 };
struct CAppSettings {
    int nStartupWindowMode = STARTUPWND_SPECIFIED, nAudioWindowMode = 0;
    int nAutoFitFactor = 50, nPlaybackWindowMode = 0, nAutoScaleFactor = 100;
    CSize szLastWindowSize{0, 0}, szSpecifiedWndSize{800, 520};
    CPoint ptLastWindowPos{0, 0};
    bool bRememberWindowPos = false, bResetWindowAfterClosingFile = false;
    bool bSnapToDesktopEdges = false, bLimitWindowProportions = false;
    CString strFullScreenMonitor = L"Current";
};
static CAppSettings settings;
static HWND player;
static CRect startup{0, 0, 0, 0}, lastNormal{0, 0, 0, 0};
static CSize video{0, 0};
static HWND canopy_player_window() { return player; }
static CAppSettings& AfxGetAppSettings() { return settings; }
HMONITOR canopy_fullscreen_monitor() { return nullptr; }
static void mpc_movie_size(int* x, int* y) { *x = video.cx; *y = video.cy; }

// Simulate moving between monitors without depending on the desktop configuration.
static UINT simulatedDpi = 96;
static BOOL monitorInfo(HMONITOR, MONITORINFO* info) {
    info->rcWork = info->rcMonitor = RECT{0, 0, 1600, 900};
    return TRUE;
}
#define GetDpiForWindow(hwnd) simulatedDpi
#define GetMonitorInfoW monitorInfo
#include "geometry.inc"
#undef GetMonitorInfoW
#undef GetDpiForWindow

static CRect outer() {
    CRect rect;
    GetWindowRect(player, &rect);
    return rect;
}

static int clientHeight() {
    CRect rect;
    GetClientRect(player, &rect);
    return rect.Height();
}

static void apply(int height, bool playing = true, bool fullscreen = false) {
    mpc_audio_height(height);
    position_player(player, playing, fullscreen);
}

// Keep failures noninteractive, including on Windows debug runtimes.
#define CHECK(test) do { if (!(test)) { \
    std::fprintf(stderr, "Compact audio check failed at line %d: %s\n", __LINE__, #test); \
    return 1; \
} } while (false)

int main() {
    player = CreateWindowExW(0, L"STATIC", L"", WS_OVERLAPPEDWINDOW, 30, 30, 800, 520,
                             nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
    CHECK(player && !IsWindowVisible(player));
    apply(0, false);
    const CRect initial = outer();
    const int normal = clientHeight();
    CHECK(initial.Size() == settings.szSpecifiedWndSize);
    for (int mode : {0, 1}) {
        settings.nAudioWindowMode = mode;
        apply(216);
        CHECK(outer() == initial && !canopy_audio_compact());
    }

    settings.nAudioWindowMode = 2;
    apply(216);
    CHECK(clientHeight() == 216 && outer().TopLeft() == initial.TopLeft());
    CHECK(canopy_audio_compact() && lastNormal == initial);
    CHECK(!CatalogGeneral::currentSize(settings).empty());
    CHECK(settings.szSpecifiedWndSize == initial.Size());
    apply(420);
    CHECK(clientHeight() == 420 && lastNormal == initial);
    apply(216);

    CRect drag(30, 30, 742, 410);
    CHECK(adjust_drag(player, WM_SIZING, WMSZ_BOTTOMRIGHT, reinterpret_cast<LPARAM>(&drag)));
    CHECK(drag.Width() == 712 && drag.Height() == outer().Height());
    CHECK(SetWindowPos(player, nullptr, 33, 44, drag.Width(), drag.Height(), SWP_NOZORDER | SWP_NOACTIVATE));
    apply(216);
    CHECK(lastNormal == CRect(33, 44, 745, 564));
    simulatedDpi = 144;
    apply(216);
    CHECK(clientHeight() == 324);
    CHECK(lastNormal.Height() == MulDiv(normal, 144, 96) + outer().Height() - clientHeight());
    simulatedDpi = 96;
    apply(216);

    // Simulate these states through style bits without ever calling ShowWindow.
    const CRect compact = outer();
    const auto style = GetWindowLongPtrW(player, GWL_STYLE);
    for (auto state : {WS_MAXIMIZE, WS_MINIMIZE}) {
        SetWindowLongPtrW(player, GWL_STYLE, style | state);
        CHECK(state == WS_MAXIMIZE ? IsZoomed(player) : IsIconic(player));
        apply(0);
        CHECK(outer() == compact && lastNormal.Height() == 520 && !IsWindowVisible(player));
        SetWindowLongPtrW(player, GWL_STYLE, style);
    }
    apply(0, true, true);
    CHECK(outer() == compact && lastNormal.Height() == 520);
    apply(216);

    // A playlist can replace audio with video without an intervening close.
    video = CSize(640, 360);
    apply(0);
    CHECK(clientHeight() == normal && outer().Width() == 712 && movie == video);
    CHECK(CatalogGeneral::currentSize(settings).empty());
    CHECK(settings.szSpecifiedWndSize == CSize(712, 520));
    video = CSize(0, 0);
    apply(216);
    apply(0, false);
    CHECK(outer().Height() == 520 && lastNormal == outer() && !canopy_audio_compact());
    apply(216);
    settings.nAudioWindowMode = 1;
    apply(216);
    CHECK(outer().Height() == 520 && !canopy_audio_compact());

    // Restoring near the bottom edge must keep the transport on screen.
    settings.nAudioWindowMode = 2;
    apply(216);
    CHECK(SetWindowPos(player, nullptr, 33, 620, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE));
    apply(0, false);
    CHECK(outer().bottom == 900 && outer().Height() == 520);
    CHECK(!IsWindowVisible(player) && DestroyWindow(player));
    std::puts("PASS compact audio geometry, menu, drag, DPI, maximize, minimize, fullscreen, restoration and saved dimensions.");
}
