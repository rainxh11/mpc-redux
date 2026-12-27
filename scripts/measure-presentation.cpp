// Optional helper for check-click-latency.py. Timestamp the center frame number with
// DXGI on the test display without including GDI screen readback in the latency.
#include <windows.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <wrl/client.h>
#include <cstdio>
#include <cmath>
#include <cstdlib>
using Microsoft::WRL::ComPtr;
#define OK(call)                                                                                             \
    do {                                                                                                     \
        auto code = (call);                                                                                  \
        if (FAILED(code)) {                                                                                  \
            fprintf(stderr, "Failed line %d: %lx\n", __LINE__, code);                                        \
            exit(1);                                                                                         \
        }                                                                                                    \
    } while (0)
long long now() {
    LARGE_INTEGER q;
    QueryPerformanceCounter(&q);
    return q.QuadPart;
}
int main(int argc, char **argv) {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    if (argc != 5)
        return 1;
    HWND h = (HWND)atoll(argv[1]);
    int pairs = atoi(argv[2]);
    HWND frame = (HWND)atoll(argv[4]);
    DWORD pid = 0, owner = 0;
    GetWindowThreadProcessId(h, &pid);
    GetWindowThreadProcessId(frame, &owner);
    if (!pid || pid != owner || pid != strtoul(argv[3], nullptr, 10))
        return 1;
    HMONITOR mon = MonitorFromWindow(h, MONITOR_DEFAULTTONULL);
    MONITORINFO info{sizeof(info)};
    if (!mon || !GetMonitorInfoW(mon, &info) || info.dwFlags & MONITORINFOF_PRIMARY)
        return 2;
    RECT r;
    GetClientRect(h, &r);
    POINT p{r.right / 2, r.bottom / 2};
    ClientToScreen(h, &p);
    ComPtr<IDXGIFactory1> factory;
    OK(CreateDXGIFactory1(IID_PPV_ARGS(&factory)));
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> ctx;
    ComPtr<IDXGIOutputDuplication> dup;
    for (UINT i = 0; !dup; ++i) {
        ComPtr<IDXGIAdapter1> a;
        OK(factory->EnumAdapters1(i, &a));
        for (UINT j = 0;; ++j) {
            ComPtr<IDXGIOutput> o;
            if (FAILED(a->EnumOutputs(j, &o)))
                break;
            DXGI_OUTPUT_DESC desc;
            OK(o->GetDesc(&desc));
            if (desc.Monitor != mon)
                continue;
            p.x -= desc.DesktopCoordinates.left;
            p.y -= desc.DesktopCoordinates.top;
            OK(D3D11CreateDevice(a.Get(), D3D_DRIVER_TYPE_UNKNOWN, 0, 0, nullptr, 0, D3D11_SDK_VERSION,
                                 &device, 0, &ctx));
            ComPtr<IDXGIOutput1> out;
            OK(o.As(&out));
            OK(out->DuplicateOutput(device.Get(), &dup));
            break;
        }
    }
    D3D11_TEXTURE2D_DESC td{};
    const double scale = fmin(r.right / 1280., r.bottom / 720.);
    td.Width = UINT(round(64 * scale));
    if (td.Width < 16 || p.x < int(td.Width / 2) || p.y < 0)
        return 2;
    td.Height = td.MipLevels = td.ArraySize = td.SampleDesc.Count = 1;
    td.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
    td.Usage = D3D11_USAGE_STAGING;
    td.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    ComPtr<ID3D11Texture2D> pixel;
    OK(device->CreateTexture2D(&td, 0, &pixel));
    LARGE_INTEGER freq;
    QueryPerformanceFrequency(&freq);
    double ms = freq.QuadPart / 1000.;
    // Decode a six-bit frame number between black and white reference bars.
    // Absolute brightness can change during HDR tone mapping and overlay fades.
    int prev = -1;
    long long last = 0;
    auto sample = [&](DWORD timeout) {
        DXGI_OUTDUPL_FRAME_INFO fi;
        ComPtr<IDXGIResource> frame;
        auto hr = dup->AcquireNextFrame(timeout, &fi, &frame);
        if (hr == DXGI_ERROR_WAIT_TIMEOUT)
            return false;
        OK(hr);
        bool change = false;
        if (fi.LastPresentTime.QuadPart) {
            ComPtr<ID3D11Texture2D> tex;
            OK(frame.As(&tex));
            UINT left = UINT(p.x) - td.Width / 2;
            D3D11_BOX box{left, UINT(p.y), 0, left + td.Width, UINT(p.y + 1), 1};
            ctx->CopySubresourceRegion(pixel.Get(), 0, 0, 0, 0, tex.Get(), 0, &box);
            D3D11_MAPPED_SUBRESOURCE map;
            OK(ctx->Map(pixel.Get(), 0, D3D11_MAP_READ, 0, &map));
            auto bar = [&](int index) {
                auto x = td.Width * (2 * index + 1) / 16;
                return static_cast<const unsigned char *>(map.pData)[4 * x + 1];
            };
            const int black = bar(0), white = bar(7);
            int v = 0;
            for (int bit = 0; bit < 6; ++bit)
                if (2 * bar(bit + 1) > black + white)
                    v |= 1 << bit;
            ctx->Unmap(pixel.Get(), 0);
            if (white - black >= 60 && v != prev) {
                prev = v;
                change = true;
                last = fi.LastPresentTime.QuadPart;
            }
        }
        OK(dup->ReleaseFrame());
        return change;
    };
    // Check uninterrupted playback before measuring presses. A gap here can
    // also mean that desktop duplication missed a frame under load.
    const auto warmup = now() + ms * 250;
    while (now() < warmup)
        sample(5);
    int changes = 0, gaps = 0;
    const auto steady = now() + ms * 2000;
    while (now() < steady) {
        int previous = prev;
        if (sample(5) && previous >= 0) {
            ++changes;
            gaps += (prev - previous + 63) % 64;
        }
    }
    printf("steady %d %d\n", changes, gaps);
    for (int i = 0; i < pairs * 2; i++) {
        // Reverse the order for each pair to avoid favoring one path at a
        // recurring phase of the presentation cycle.
        bool native = (i % 4 == 1 || i % 4 == 2);
        auto press = [&](bool down, bool play) {
            if (native) {
                if (down)
                    SendMessageW(frame, WM_COMMAND, play ? 887 : 888, 0);
            } else {
                LPARAM point = MAKELPARAM(r.right / 2 + (play ? 55 : -55), r.bottom / 2);
                SendMessageW(h, down ? WM_LBUTTONDOWN : WM_LBUTTONUP, down, point);
            }
        };
        // Vary the phase of the press relative to presentation. Drain prior frames.
        auto end = now() + ms * (175 + i % 7 * 3);
        while (now() < end)
            sample(2);
        if (prev >= 0 && now() - last > ms * 150) {
            auto stale = last;
            while (now() - stale < ms * 1000 && !sample(5)) {
            }
            fprintf(stderr, "Presentation gap before pause %d of %.1f ms.\n", i, (now() - stale) / ms);
        }
        if (prev < 0 || now() - last > ms * 150) {
            fprintf(stderr, "Frame number unavailable or stationary before pause %d (frame %d, steady %d).\n",
                    i, prev, changes);
            return 3;
        }
        int before = prev;
        auto pause = now();
        press(true, false);
        while (now() - pause < ms * 130) {
            if (sample(3) && last < pause)
                before = prev;
        }
        int advanced = (prev - before + 64) % 64;
        int paused = prev;
        press(false, false);
        auto start = now();
        press(true, true);
        while (now() - start < ms * 350) {
            if (sample(5) && last >= start)
                break;
        }
        press(false, true);
        if (last < start) {
            fprintf(stderr, "No marker change on resume. Check that the test window is unobstructed.\n");
            return 3;
        }
        auto first = last;
        int resumed = prev;
        while (now() - first < ms * 200 && !sample(5)) {
        }
        if (last == first) {
            fprintf(stderr, "No second frame after resume.\n");
            return 3;
        }
        printf("%s %d %.3f %.3f %d %d\n", native ? "native" : "GPUI", advanced,
               (first - start) / ms, (last - first) / ms, (resumed - paused + 64) % 64, (prev - resumed + 64) % 64);
    }
}
