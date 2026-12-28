// The script supplies the production declarations and method implementations.
#define NOMINMAX
#include <winsock2.h>
#include <windows.h>
#include <atlbase.h>
#include <atlstr.h>
#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <deque>
#include <string>
#include <vector>

#define PURE = 0
#define DLog(...) ((void)0)
struct CCritSec {};
struct CAutoLock { explicit CAutoLock(CCritSec*) {} };
struct CWnd {
    static CWnd* FromHandle(HWND) { static CWnd wnd; return &wnd; }
};
struct CAsyncSocket {
    SOCKET m_hSocket = INVALID_SOCKET;
    bool createResult = true, connectResult = false;
    int socketError = WSAEWOULDBLOCK, creates = 0, connects = 0, closes = 0;
    std::deque<std::string> chunks;
    BOOL Create() { ++creates; if (!createResult) return FALSE; m_hSocket = 42; return TRUE; }
    BOOL Connect(LPCTSTR, UINT) { ++connects; return connectResult; }
    int GetLastError() { return socketError; }
    void Close() { ++closes; m_hSocket = INVALID_SOCKET; }
    BOOL ShutDown(int) { return TRUE; }
    int Receive(void* buffer, int length, int) {
        if (chunks.empty()) return SOCKET_ERROR;
        auto& s = chunks.front();
        int n = (std::min)(length, static_cast<int>(s.size()));
        memcpy(buffer, s.data(), n);
        s.erase(0, n);
        if (s.empty()) chunks.pop_front();
        return n;
    }
    void OnReceive(int) {}
};
struct Command {
    CString name;
    CStringA rmcmd;
    int rmrepcnt;
    WORD cmd;
    CString GetName() const { return name; }
};
struct CAppSettings { std::vector<Command> wmcmds; } settings;
CAppSettings& AfxGetAppSettings() { return settings; }
CStringA TToA(const CString& s) { return CStringA(s); }
std::vector<UINT> queued;
BOOL canopy_queue(UINT cmd) { queued.push_back(cmd); return TRUE; }
#include "winlirc_types.inc"
#include "winlirc_methods.inc"

struct Client : CWinLircClient {
    using CRemoteCtrlClient::OnConnect;
    using CRemoteCtrlClient::OnClose;
    using CRemoteCtrlClient::OnReceive;
    void receive(std::string data) {
        chunks.emplace_back(std::move(data));
        while (!chunks.empty()) OnReceive(0);
    }
};
#define CHECK(expr) do { if (!(expr)) { \
    std::fprintf(stderr, "%s:%d: %s\n", __func__, __LINE__, #expr); return false; \
} } while (false)
static Client client() {
    Client c;
    c.SetHWND(reinterpret_cast<HWND>(1));
    return c;
}
static void init() {
    settings.wmcmds = {{L"Play Pause", "toggle", 0, 101}, {L"Volume Up", "volup", 2, 202}};
    queued.clear();
}
static bool reconnect() {
    init(); auto c = client();
    c.Connect(L"127.0.0.1:8765");
    CHECK(c.GetStatus() == 2);
    c.OnConnect(0);
    CHECK(c.GetStatus() == 1);
    c.DisConnect();
    CHECK(c.GetStatus() == 0);
    c.Connect(L"127.0.0.1:8765");
    CHECK(c.connects == 2 && c.GetStatus() == 2);
    c.OnClose(0);
    CHECK(c.GetStatus() == 0);
    c.Connect(L"127.0.0.1:8765");
    CHECK(c.connects == 3 && c.GetStatus() == 2);
    return true;
}
static bool createError() {
    init(); auto c = client();
    c.createResult = false;
    c.Connect(L"127.0.0.1:8765");
    CHECK(c.GetStatus() == 0 && c.connects == 0);
    return true;
}
static bool connectError() {
    init(); auto c = client();
    c.socketError = WSAECONNREFUSED;
    c.Connect(L"127.0.0.1:8765");
    CHECK(c.GetStatus() == 0 && c.connects == 1);
    c.socketError = WSAEWOULDBLOCK;
    c.Connect(L"127.0.0.1:8765");
    CHECK(c.GetStatus() == 2 && c.connects == 2);
    c.OnConnect(WSAECONNREFUSED);
    CHECK(c.GetStatus() == 0);
    return true;
}
static bool immediateSuccess() {
    init(); auto c = client();
    c.connectResult = true;
    c.Connect(L"127.0.0.1:8765");
    CHECK(c.GetStatus() == 1 && c.connects == 1);
    return true;
}
static bool invalidAddress() {
    init(); auto c = client();
    for (auto address : {L":8765", L"localhost:0", L"localhost:65536", L"localhost:8765junk"}) {
        c.Connect(address);
        CHECK(c.GetStatus() == 0 && c.connects == 0);
    }
    return true;
}
static bool fragmented() {
    init(); auto c = client();
    c.receive("0000 00 tog");
    CHECK(queued.empty());
    c.receive("gle remote\n");
    CHECK((queued == std::vector<UINT>{101}));
    return true;
}
static bool coalesced() {
    init(); auto c = client();
    c.receive("0000 00 toggle remote\r\n0000 00 101 remote\n0000 00 Play_Pause remote\n");
    CHECK((queued == std::vector<UINT>{101, 101, 101}));
    return true;
}
static bool repeats() {
    init(); auto c = client();
    c.receive("0000 00 volup remote\n0000 01 volup remote\n0000 02 volup remote\n0000 03 toggle remote\n");
    CHECK((queued == std::vector<UINT>{202, 202}));
    return true;
}
static bool stale() {
    init(); auto c = client();
    c.receive("0000 00 tog");
    CHECK(queued.empty());
    c.DisConnect();
    c.Connect(L"127.0.0.1:8765");
    c.receive("gle remote\n");
    CHECK(queued.empty());
    c.receive("0000 00 tog");
    c.OnClose(0);
    c.receive("gle remote\n");
    CHECK(queued.empty());
    c.receive("0000 00 toggle remote\n");
    CHECK((queued == std::vector<UINT>{101}));
    return true;
}
static bool oversized() {
    init(); auto c = client();
    c.receive(std::string("0000 00 volup ") + std::string(4097, 'x') + "\n0000 00 toggle remote\n");
    CHECK((queued == std::vector<UINT>{101}));
    return true;
}
static bool nulLine() {
    init(); auto c = client();
    std::string input = "0000 00 volup remote";
    input.push_back('\0');
    input += "junk\n0000 00 toggle remote\n";
    c.receive(input);
    CHECK((queued == std::vector<UINT>{101}));
    return true;
}
int main() {
    struct Test { const char* name; bool (*run)(); } tests[] = {
        {"reconnect", reconnect}, {"create error", createError}, {"connect error", connectError},
        {"immediate success", immediateSuccess}, {"invalid address", invalidAddress},
        {"fragmented", fragmented}, {"coalesced", coalesced}, {"repeats", repeats},
        {"stale", stale}, {"oversized", oversized}, {"NUL line", nulLine},
    };
    int failed = 0;
    for (auto& t : tests) {
        bool ok = t.run();
        std::printf("%s: %s\n", t.name, ok ? "PASS" : "FAIL");
        failed += !ok;
    }
    return failed ? 1 : 0;
}
