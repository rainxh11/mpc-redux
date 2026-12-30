#pragma once

// Activation contexts are thread-local. The graph and the property dialogs
// can run on different threads, so scope each COM operation independently.
class MpcVrScope {
    ULONG_PTR cookie = 0;
public:
    explicit MpcVrScope(REFCLSID clsid);
    ~MpcVrScope();
    MpcVrScope(const MpcVrScope&) = delete;
    MpcVrScope& operator=(const MpcVrScope&) = delete;
};

HRESULT canopy_check_renderer(REFCLSID clsid);
