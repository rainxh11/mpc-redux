#pragma once
#include <bitset>

// The low word of an ACCEL is either a virtual key or a UTF-16 code unit.
// Keep the kind separate even when both have the same numeric value.
namespace player_keys {
constexpr int character_flag = 0x20000000;
constexpr int modifiers = FALT | FSHIFT | FCONTROL;

// These keys belong to a visible GPUI menu before tuner or accelerator routing.
inline bool menu_navigation(bool active, int key, int mods) {
    if (!active) return false;
    if (key == VK_TAB) return mods == 0 || mods == FSHIFT;
    if (mods) return false;
    switch (key) {
        case VK_LEFT: case VK_RIGHT: case VK_UP: case VK_DOWN:
        case VK_HOME: case VK_END: case VK_PRIOR: case VK_NEXT:
        case VK_RETURN: case VK_ESCAPE: return true;
        default: return false;
    }
}

inline int packed(const ACCEL& c) {
    if (!c.key) return 0;
    if (!(c.fVirt & FVIRTKEY)) return character_flag | ((c.fVirt & FALT) << 16) | c.key;
    return ((c.fVirt & modifiers) << 16) | c.key;
}

template<class Commands>
int resolve(const Commands& commands, int key, int mods, bool character) {
    // For WM_CHAR Windows has already applied Shift and Ctrl to the text.
    const int mask = character ? FALT : modifiers;
    const auto matches = [&](const ACCEL& c) {
        return bool(c.fVirt & FVIRTKEY) != character && (c.fVirt & mask) == (mods & mask);
    };
    if (!key) return 0;
    const ACCEL* space = nullptr;
    for (const auto& c : commands) {
        if (c.key == key && matches(c)) return c.cmd;
        if (!space && c.key == VK_SPACE) space = &c;
    }
    // HandlerForCreateAcceleratorTable appends a copy of the first Space
    // binding. An explicit VK_PROCESSKEY binding takes priority.
    return key == VK_PROCESSKEY && space && matches(*space) ? space->cmd : 0;
}

// GPUI calls TranslateMessage before DispatchMessage. When the subclass
// handles a virtual key, its translated character may already be queued.
// Match by scan code (including the extended bit), even as modifiers change.
class Presses {
    std::bitset<512> taken;
    static unsigned scan(LPARAM flags) { return (flags >> 16) & 0x1ff; }
public:
    void reset() { taken.reset(); }
    void down(LPARAM flags, bool consumed) {
        if (const unsigned code = scan(flags)) taken[code] = consumed;
    }
    bool handled(LPARAM flags) const { return taken[scan(flags)]; }
    bool release(LPARAM flags) {
        const bool consumed = handled(flags);
        down(flags, false);
        return consumed;
    }
};
}
