#include "stdafx.h"
#include "MainFrm.h"
#include "catalog.h"
#include "Misc.h"

void catalog_mouse(Catalog& c) {
    auto& s = c.s;
    const auto& d = c.defaults;
    c.group = L"Mouse › Buttons";
    auto bind = [&c](CString id, CString name, UINT& target, UINT factory,
                     std::vector<UINT> ids, Catalog::Labels labels) {
        auto index = [&](UINT v) {
            for (int i = 0; i < int(ids.size()); ++i) if (ids[i] == v) return i;
            return 0;
        };
        c.choice(L"mouse." + id, name, index(target), index(factory), labels,
                 [&target,ids](int i) { target = ids[i]; return CString(); });
    };
    bind(L"left",L"Left click",s.nMouseLeftClick,d.nMouseLeftClick,
         {0,ID_PLAY_PLAYPAUSE},{L"None", L"Play or pause"});
    bind(L"double",L"Double click",s.nMouseLeftDblClick,d.nMouseLeftDblClick,
         {0,ID_PLAY_PLAYPAUSE,ID_VIEW_FULLSCREEN,ID_VIEW_FULLSCREEN_2},
         {L"None", L"Play or pause", L"Fullscreen", L"Fullscreen (secondary)"});
    bind(L"right",L"Right click",s.nMouseRightClick,d.nMouseRightClick,
         {0,ID_MENU_PLAYER_LONG,ID_MENU_PLAYER_SHORT},{L"Automatic menu", L"Full menu", L"Short menu"});
    auto& recent = c.toggle(L"mouse.recent",L"Open recent file when idle",s.bMouseLeftClickOpenRecent,d.bMouseLeftClickOpenRecent,
        [&s](bool v){ s.bMouseLeftClickOpenRecent=v; return CString(); });
    if (!s.nMouseLeftClick) recent.disabled=L"Assign Play or pause to left click first.";
    c.toggle(L"mouse.move",L"Drag the video to move the window",s.bMouseEasyMove,d.bMouseEasyMove,
        [&s](bool v){ s.bMouseEasyMove=v; return CString(); });
    c.toggle(L"mouse.hold",L"Speed up while holding the left button",s.bMouseLeftLongPressSpeed,d.bMouseLeftLongPressSpeed,
        [&s](bool v){ s.bMouseLeftLongPressSpeed=v; return CString(); });
    const CString disabled = s.bMouseLeftLongPressSpeed ? L"" : L"Enable speed up on hold first.";
    c.number(L"mouse.rate",L"Hold speed multiplier",s.nMouseLeftLongPressSpeedRate,d.nMouseLeftLongPressSpeedRate,2,8,
        [&s](int v){ s.nMouseLeftLongPressSpeedRate=v; return CString(); }).disabled=disabled;
    c.choice(L"mouse.delay",L"Hold delay",s.nMouseLeftLongPressSpeedDelay/100-3,d.nMouseLeftLongPressSpeedDelay/100-3,
        {L"300 ms",L"400 ms",L"500 ms"},[&s](int i){ s.nMouseLeftLongPressSpeedDelay=300+i*100; return CString(); }).disabled=disabled;

    std::vector<UINT> ids{0};
    Catalog::Labels labels{L"None"};
    for (auto cmd : s.wmcmds) {
        ids.push_back(cmd.cmd);
        labels.push_back(cmd.GetName());
    }
    using Assignment = CAppSettings::MOUSE_ASSIGNMENT;
    auto button = [&](CString id, CString name, Assignment& a, const Assignment& def) {
        c.group = L"Mouse › " + name;
        bind(id+L".normal",name,a.normal,def.normal,ids,labels);
        bind(id+L".ctrl",L"Ctrl + "+name,a.ctrl,def.ctrl,ids,labels);
        bind(id+L".shift",L"Shift + "+name,a.shift,def.shift,ids,labels);
        bind(id+L".right",L"Right button + "+name,a.rbtn,def.rbtn,ids,labels);
    };
    button(L"middle",L"Middle click",s.MouseMiddleClick,d.MouseMiddleClick);
    button(L"x1",L"Back button",s.MouseX1Click,d.MouseX1Click);
    button(L"x2",L"Forward button",s.MouseX2Click,d.MouseX2Click);
    button(L"up",L"Wheel up",s.MouseWheelUp,d.MouseWheelUp);
    button(L"down",L"Wheel down",s.MouseWheelDown,d.MouseWheelDown);
    button(L"leftward",L"Wheel left",s.MouseWheelLeft,d.MouseWheelLeft);
    button(L"rightward",L"Wheel right",s.MouseWheelRight,d.MouseWheelRight);
}

extern "C" int mpc_mouse(int action, int flags) {
    auto& s = AfxGetAppSettings();
    if (action == 0) return s.bMouseEasyMove;
    if (action == MOUSE_CLICK_RIGHT) return s.nMouseRightClick ? s.nMouseRightClick : ID_MENU_PLAYER_LONG;
    if (action == MOUSE_CLICK_LEFT && !s.bMouseLeftClickOpenRecent && (flags & 0x10000)) return 0;
    return AssignedMouseToCmd(action,flags);
}
