// The runner extracts the production tray code; every desktop API it calls
// is replaced below. No real HWND, cursor, foreground or display is touched.
#define NOMINMAX
#include <Windows.h>
#include <algorithm>
#include <atomic>
#include <cstdio>
#include <string>
#include <vector>

struct CRect : RECT {
    CRect() : RECT{} {}
    CRect(const RECT& r) : RECT{r} {}
    CRect(int l, int t, int r, int b) : RECT{l, t, r, b} {}
    int Width() const { return right - left; }
    int Height() const { return bottom - top; }
    void DeflateRect(int x, int y) { left += x; right -= x; top += y; bottom -= y; }
    void SetRectEmpty() { left = top = right = bottom = 0; }
};
struct FakeMonitor { RECT work; bool primary; };
struct FakeWindow { bool valid = true, visible = false, iconic = false, maximized = false; FakeMonitor* monitor = nullptr; UINT dpi = 96; };
struct Position { HWND window, after; int x, y, width, height; UINT flags; };
static HWND handle(FakeWindow& window) { return reinterpret_cast<HWND>(&window); }
static HMONITOR handle(FakeMonitor& monitor) { return reinterpret_cast<HMONITOR>(&monitor); }
static FakeWindow& win(HWND window) { return *reinterpret_cast<FakeWindow*>(window); }
static FakeMonitor& mon(HMONITOR monitor) { return *reinterpret_cast<FakeMonitor*>(monitor); }
static std::atomic<HWND> chrome{nullptr};
static std::vector<unsigned> queued;
static std::vector<Position> positions;
static std::vector<std::pair<HWND, int>> shows;
static std::vector<HWND> raised;
static HWND foreground = nullptr, clipped = nullptr;
static CRect clipRect;
static int clipRadius = 0;
static POINT cursor{};
static bool cursorOk = true, testSecondary = false, infoOk = true, positionOk = true, foregroundOk = true;
static FakeMonitor *pointMonitor = nullptr;
static BOOL canopy_queue(unsigned id) { queued.push_back(id); return TRUE; }
static BOOL fakeCursor(POINT* out) { if (!cursorOk) return FALSE; *out = cursor; return TRUE; }
static BOOL fakeIsWindow(HWND window) { return window && win(window).valid; }
static BOOL fakeIsIconic(HWND window) { return win(window).iconic; }
static BOOL fakeIsVisible(HWND window) { return win(window).visible; }
static BOOL fakeShow(HWND window, int command) {
    shows.push_back({window, command});
    win(window).visible = true;
    if (command == SW_RESTORE) { win(window).iconic = false; win(window).maximized = false; }
    return TRUE;
}
static BOOL fakeForeground(HWND window) {
    raised.push_back(window);
    if (foregroundOk) foreground = window;
    return foregroundOk;
}
static HWND fakeGetForeground() { return foreground; }
static DWORD fakeEnvironment(const wchar_t*, wchar_t* out, DWORD size) {
    if (!testSecondary || size < 2) return 0;
    out[0] = L'1'; out[1] = 0; return 1;
}
static HMONITOR fakeMonitorWindow(HWND window, DWORD) {
    return window && win(window).monitor ? handle(*win(window).monitor) : nullptr;
}
static HMONITOR fakeMonitorPoint(POINT, DWORD) { return pointMonitor ? handle(*pointMonitor) : nullptr; }
static BOOL fakeMonitorInfo(HMONITOR monitor, MONITORINFO* info) {
    if (!monitor || !infoOk) return FALSE;
    info->rcWork = mon(monitor).work;
    info->dwFlags = mon(monitor).primary ? MONITORINFOF_PRIMARY : 0;
    return TRUE;
}
static BOOL fakeEmpty(const RECT* rect) { return rect->right <= rect->left || rect->bottom <= rect->top; }
static BOOL fakePosition(HWND window, HWND after, int x, int y, int width, int height, UINT flags) {
    positions.push_back({window, after, x, y, width, height, flags});
    if (!positionOk) return FALSE;
    // Moving into the target work area gives the popup its destination DPI.
    if (pointMonitor && x == pointMonitor->work.left && y == pointMonitor->work.top)
        win(window).monitor = pointMonitor;
    return TRUE;
}
static UINT fakeDpi(HWND window) { return win(window).dpi; }
static int fakeMulDiv(int number, int numerator, int denominator) {
    return int((static_cast<long long>(number) * numerator + denominator / 2) / denominator);
}
struct PlayerClip {
    void apply(HWND window, CRect rect, int radius, bool) { clipped = window; clipRect = rect; clipRadius = radius; }
};
#define GetCursorPos fakeCursor
#define IsWindow fakeIsWindow
#define IsIconic fakeIsIconic
#define IsWindowVisible fakeIsVisible
#define ShowWindow fakeShow
#define SetForegroundWindow fakeForeground
#define GetForegroundWindow fakeGetForeground
#define GetEnvironmentVariableW fakeEnvironment
#define MonitorFromWindow fakeMonitorWindow
#define MonitorFromPoint fakeMonitorPoint
#define GetMonitorInfoW fakeMonitorInfo
#define IsRectEmpty fakeEmpty
#define SetWindowPos fakePosition
#define GetDpiForWindow fakeDpi
#define MulDiv fakeMulDiv
#include "tray.inc"

#define CHECK(test) do { if (!(test)) { std::fprintf(stderr, "Tray check failed at line %d: %s\n", __LINE__, #test); return 1; } } while (false)
static void reset() {
    chrome = nullptr; queued.clear(); positions.clear(); shows.clear(); raised.clear();
    foreground = clipped = nullptr; clipRect.SetRectEmpty(); clipRadius = 0;
    cursor = {}; cursorOk = infoOk = positionOk = foregroundOk = true;
    testSecondary = false; pointMonitor = nullptr; trayAnchor = {};
}
int main() {
    FakeMonitor primary{{0, 0, 1920, 1040}, true}, secondary{{-1600, -200, 0, 700}, false};
    FakeWindow player{true, true, false, false, &primary}, popup{true, false, false, false, &primary};
    HWND ui = handle(player), menu = handle(popup);
    reset(); cursor = {-100, 500}; canopy_tray_menu();
    CHECK(queued == std::vector<unsigned>{0x10019} && trayAnchor.x == -100 && trayAnchor.y == 500);
    cursorOk = false; canopy_tray_menu(); CHECK(queued.size() == 1);

    for (int state = 0; state < 4; ++state) {
        reset(); player = {true, state >= 2, state == 0, state == 3, &primary};
        mpc_restore_player(ui);
        CHECK(raised.size() == 1 && raised[0] == ui);
        if (state == 0) CHECK(shows.size() == 1 && shows[0].second == SW_RESTORE);
        else if (state == 1) CHECK(shows.size() == 1 && shows[0].second == SW_SHOW);
        else CHECK(shows.empty());
        if (state == 3) CHECK(player.maximized);
    }
    reset(); player.valid = false; mpc_restore_player(ui); CHECK(shows.empty() && raised.empty());
    player = {true, true, false, false, &primary};

    reset(); chrome = ui; popup = {true, false, false, false, &primary, 96}; pointMonitor = &primary;
    trayAnchor = {1910, 1030}; CHECK(mpc_present_tray(menu, 4));
    CHECK(positions.size() == 1 && positions[0].window == menu && positions[0].after == HWND_TOPMOST);
    CHECK(positions[0].x == 1576 && positions[0].y == 880 && positions[0].width == 336 && positions[0].height == 150);
    CHECK(clipped == menu && clipRadius == 10 && shows.size() == 1 && shows[0].first == menu && shows[0].second == SW_SHOW);
    CHECK(raised.size() == 1 && raised[0] == menu && player.visible);

    reset(); chrome = ui; player.monitor = &secondary; popup = {true, false, false, false, &secondary, 144};
    pointMonitor = &primary; testSecondary = true; trayAnchor = {1000, 1000};
    CHECK(mpc_present_tray(menu, 4));
    CHECK(positions.size() == 1 && positions[0].x == -516 && positions[0].y == 463);
    CHECK(positions[0].width == 504 && positions[0].height == 225 && clipRadius == 15);
    CHECK(positions[0].x >= secondary.work.left && positions[0].y >= secondary.work.top);
    CHECK(positions[0].x + positions[0].width <= secondary.work.right && positions[0].y + positions[0].height <= secondary.work.bottom);

    reset(); chrome = ui; player.monitor = &primary; popup.monitor = &primary; testSecondary = true;
    CHECK(!mpc_present_tray(menu, 4) && positions.empty() && shows.empty() && raised.empty());
    reset(); chrome = ui; pointMonitor = &secondary; popup = {true, false, false, false, &primary, 96};
    trayAnchor = {-1595, -195}; CHECK(mpc_present_tray(menu, 100));
    CHECK(positions.size() == 2 && positions[0].x == -1600 && positions[0].y == -200);
    CHECK(positions[1].x == -1592 && positions[1].y == -192 && positions[1].height == 620);
    CHECK(positions[1].x + positions[1].width <= secondary.work.right);
    const CRect tiny = tray_bounds(CRect(-100, -80, -20, -20), POINT{-500, -500}, 0, 96);
    CHECK(tiny.left >= -100 && tiny.top >= -80 && tiny.right <= -20 && tiny.bottom <= -20);
    CHECK(tiny.Width() == 64 && tiny.Height() == 44); // margin and one-row minimum

    reset(); chrome = ui; pointMonitor = &primary; popup = {true, false, false, false, &primary, 96};
    CHECK(!mpc_present_tray(ui, 4));
    popup.valid = false; CHECK(!mpc_present_tray(menu, 4));
    popup.valid = true; infoOk = false; CHECK(!mpc_present_tray(menu, 4));
    CHECK(positions.empty() && shows.empty() && raised.empty());
    infoOk = true; popup.dpi = 0; CHECK(!mpc_present_tray(menu, 4));
    popup.dpi = 96; positionOk = false; CHECK(!mpc_present_tray(menu, 4) && shows.empty());
    positionOk = true; foregroundOk = false; CHECK(!mpc_present_tray(menu, 4));
    CHECK(shows.size() == 1 && raised.size() == 1 && raised[0] == menu);
    std::puts("PASS tray routing, restoration, display placement and fake APIs.");
}
