#include "stdafx.h"
#include "MainFrm.h"
#include "catalog.h"
#include "filters/switcher/AudioSwitcher/IAudioSwitcherFilter.h"
#include <d3d9.h>
#include <clsids.h>
#include "DSUtil/D3D9Helper.h"
#include "filters/renderer/MpcAudioRenderer/MpcAudioRenderer.h"
#include "filters/renderer/MpcAudioRenderer/AudioDevice.h"

void canopy_apply_audio();
HWND canopy_player_window();

static constexpr char compand_preset[] = "compand=0|0:1|1:-90/-900|-70/-70|-30/-9|0/-3:6:0:0:0";

void canopy_distinct_audio_outputs(CAppSettings& s) {
    if (s.strAudioRendererDisplayName2 == s.strAudioRendererDisplayName) {
        // Match the first remaining entry in CPPageAudio's second output list.
        s.strAudioRendererDisplayName2 = s.strAudioRendererDisplayName == AUDRNDT_MPC ? L"" : AUDRNDT_MPC;
    }
}

void catalog_av(Catalog& c) {
    auto& s = c.s; auto& d = c.defaults; auto* frame = c.frame;
#define AV_BOOL(id,label,field) c.toggle(L"av." L##id,L##label,!!s.field,!!d.field,[&s,frame](bool v){s.field=v; if(frame) frame->ApplyExraRendererSettings(); return CString();})
#define AV_NUM(id,label,field,lo,hi) c.number(L"av." L##id,L##label,s.field,d.field,lo,hi,[&s,frame](int v){s.field=v; if(frame) frame->ApplyExraRendererSettings(); return CString();})
#define AV_DEC(id,label,field,lo,hi) c.decimal(L"av." L##id,L##label,s.field,d.field,lo,hi,[&s,frame](double v){s.field=v; if(frame) frame->ApplyExraRendererSettings(); return CString();})
#define AV_CHOICE(id,label,field,...) c.choice(L"av." L##id,L##label,s.field,d.field,Catalog::Labels{__VA_ARGS__},[&s,frame](int v){s.field=v; if(frame) frame->ApplyExraRendererSettings(); return CString();})
    c.group=L"Video";
    AV_BOOL("exclusive","Exclusive fullscreen",m_VRSettings.bExclusiveFullscreen);
    AV_BOOL("reset_device","Reset Direct3D device",m_VRSettings.ExtraSets.bResetDevice);
    AV_BOOL("mpcvr_fullscreen","MPC Video Renderer controls fullscreen",m_VRSettings.ExtraSets.bMPCVRFullscreenControl);
    AV_NUM("evr_buffers","EVR buffers",m_VRSettings.ExtraSets.nEVRBuffers,RS_EVRBUFFERS_MIN,RS_EVRBUFFERS_MAX);
    AV_CHOICE("output_range","Output range",m_VRSettings.ExtraSets.iEVROutputRange,L"0–255",L"16–235");
    AV_CHOICE("present","Presentation mode",m_VRSettings.ExtraSets.iPresentMode,L"Copy",L"Flip / FlipEx");
    AV_CHOICE("frame_size","Default video frame",iDefaultVideoSize,L"Half",L"Normal",L"Double",L"Stretch",L"Fit inside",L"Fit outside",L"Zoom 1",L"Zoom 2");
    {
        const std::vector<int> vals{D3DFMT_X8R8G8B8,D3DFMT_A2R10G10B10,D3DFMT_A16B16G16R16F};
        auto index=[&](int v){auto i=std::find(vals.begin(),vals.end(),v);return i==vals.end()?0:int(i-vals.begin());};
        c.choice(L"av.surface",L"Surface format",index(s.m_VRSettings.ExtraSets.iSurfaceFormat),index(d.m_VRSettings.ExtraSets.iSurfaceFormat),{L"8-bit integer",L"10-bit integer",L"16-bit floating point"},[&s,frame,vals](int v){s.m_VRSettings.ExtraSets.iSurfaceFormat=(D3DFORMAT)vals[v];if(frame)frame->ApplyExraRendererSettings();return CString();});
    }
    {
        auto scaler=[&](const wchar_t* id,const wchar_t* title,int ExtraRendererSettings::*member,std::vector<int> values,Catalog::Labels labels) {
            auto index=[&](int v){auto it=std::find(values.begin(),values.end(),v);if(it==values.end()){CString name;name.Format(L"Unavailable (%d)",v);values.push_back(v);labels.push_back(name);return int(values.size()-1);}return int(it-values.begin());};
            int current=index(s.m_VRSettings.ExtraSets.*member), factory=index(d.m_VRSettings.ExtraSets.*member);
            c.choice(id,title,current,factory,labels,[&s,frame,values,member](int v){s.m_VRSettings.ExtraSets.*member=values[v];if(frame)frame->ApplyExraRendererSettings();return CString();});
        };
        scaler(L"av.resizer",L"Upscaling",&ExtraRendererSettings::iResizer,{RESIZER_NEAREST,RESIZER_BILINEAR,RESIZER_DXVA2,RESIZER_DXVAHD,RESIZER_SHADER_BSPLINE,RESIZER_SHADER_MITCHELL,RESIZER_SHADER_CATMULL,RESIZER_SHADER_BICUBIC06,RESIZER_SHADER_BICUBIC08,RESIZER_SHADER_BICUBIC10,RESIZER_SHADER_LANCZOS2,RESIZER_SHADER_LANCZOS3},{L"Nearest neighbor",L"Bilinear",L"DXVA2",L"DXVA-HD",L"B-spline",L"Mitchell-Netravali",L"Catmull-Rom",L"Bicubic -0.6",L"Bicubic -0.8",L"Bicubic -1.0",L"Lanczos 2",L"Lanczos 3"});
        scaler(L"av.downscaler",L"Downscaling",&ExtraRendererSettings::iDownscaler,{RESIZER_NEAREST,RESIZER_BILINEAR,RESIZER_DXVA2,RESIZER_DXVAHD,DOWNSCALER_SIMPLE,DOWNSCALER_BOX,DOWNSCALER_BILINEAR,DOWNSCALER_HAMMING,DOWNSCALER_BICUBIC,DOWNSCALER_LANCZOS},{L"Nearest neighbor",L"Bilinear",L"DXVA2",L"DXVA-HD",L"Simple averaging",L"Box",L"Bilinear shader",L"Hamming",L"Bicubic",L"Lanczos"});
    }
    {
        std::vector<CString> values{L""};Catalog::Labels labels{L"Automatic"};
        auto* dx=D3D9Helper::Direct3DCreate9();
        if(dx){for(UINT i=0;i<dx->GetAdapterCount();++i){D3DADAPTER_IDENTIFIER9 a={};if(FAILED(dx->GetAdapterIdentifier(i,0,&a)))continue;wchar_t guid[50]={};if(!StringFromGUID2(a.DeviceIdentifier,guid,50))continue;CString value(guid);if(std::find(values.begin(),values.end(),value)!=values.end())continue;values.push_back(value);labels.emplace_back(CString(a.Description));}dx->Release();}
        auto index=[&](const CString& value){auto it=std::find(values.begin(),values.end(),value);if(it==values.end()){values.push_back(value);labels.push_back(L"Unavailable: "+value);return int(values.size()-1);}return int(it-values.begin());};
        int current=index(s.m_VRSettings.ExtraSets.sD3DRenderDevice),factory=index(d.m_VRSettings.ExtraSets.sD3DRenderDevice);
        c.choice(L"av.gpu",L"Direct3D device",current,factory,labels,[&s,frame,values](int v){s.m_VRSettings.ExtraSets.sD3DRenderDevice=values[v];if(frame)frame->ApplyExraRendererSettings();return CString();});
    }

    c.action(L"av.video_properties",L"Video renderer properties",false,[&s,frame](){
        CLSID clsid=CLSID_NULL;
        switch(s.m_VRSettings.iVideoRenderer){case VIDRNDT_MPCVR:clsid=CLSID_MPCVR;break;case VIDRNDT_DXR:clsid=CLSID_DXR;break;case VIDRNDT_MADVR:clsid=CLSID_madVR;break;case VIDRNDT_FRANKY:clsid=CLSID_FrankyRenderer;break;default:return CString(L"No third-party property page is available for this renderer.");}
        CComPtr<IBaseFilter> filter;if(frame && frame->m_pGB)filter=FindFilter(clsid,frame->m_pGB);if(!filter)filter.CoCreateInstance(clsid);
        CComQIPtr<ISpecifyPropertyPages> pages=filter;if(!pages)return CString(L"Renderer properties are unavailable.");
        CAUUID ids={};if(FAILED(pages->GetPages(&ids)))return CString(L"Could not obtain renderer properties.");IUnknown* object=filter;HRESULT hr=OleCreatePropertyFrame(frame?frame->GetSafeHwnd():nullptr,0,0,L"Video renderer properties",1,&object,ids.cElems,ids.pElems,0,0,nullptr);CoTaskMemFree(ids.pElems);return FAILED(hr)?CString(L"Could not open renderer properties."):CString();
    });

    c.group=L"Color correction";
#define COLOR(id,label,field,lo,hi) c.number(L"av." L##id,L##label,s.m_VRSettings.field,d.m_VRSettings.field,lo,hi,[&s,frame](int v){auto& r=s.m_VRSettings;r.field=v;if(frame){frame->SetColorControl(ProcAmp_All,r.iBrightness,r.iContrast,r.iHue,r.iSaturation);frame->ApplyExraRendererSettings();}return CString();})
    COLOR("brightness","Brightness",iBrightness,-100,100);
    COLOR("contrast","Contrast",iContrast,-100,100);
    COLOR("hue","Hue",iHue,-180,180);
    COLOR("saturation","Saturation",iSaturation,-100,100);
#undef COLOR
    AV_BOOL("color_management","Color management",m_VRSettings.ExtraSets.bColorManagementEnable);
    AV_CHOICE("color_input","Input type",m_VRSettings.ExtraSets.iColorManagementInput,L"Automatic",L"HDTV",L"SDTV NTSC",L"SDTV PAL");
    AV_CHOICE("color_light","Ambient light",m_VRSettings.ExtraSets.iColorManagementAmbientLight,L"Bright",L"Dim",L"Dark");
    AV_CHOICE("color_intent","Rendering intent",m_VRSettings.ExtraSets.iColorManagementIntent,L"Perceptual",L"Relative colorimetric",L"Saturation",L"Absolute colorimetric");
    c.group=L"Frame synchronization";
    AV_BOOL("vsync","Vertical synchronization",m_VRSettings.ExtraSets.bVSync);
    AV_BOOL("vsync_internal","Internal vertical synchronization",m_VRSettings.ExtraSets.bVSyncInternal);
    AV_BOOL("frame_correction","Frame time correction",m_VRSettings.ExtraSets.bEVRFrameTimeCorrection);
    AV_BOOL("flush_before","Flush GPU before VSync",m_VRSettings.ExtraSets.bFlushGPUBeforeVSync);
    AV_BOOL("flush_after","Flush GPU after present",m_VRSettings.ExtraSets.bFlushGPUAfterPresent);
    AV_BOOL("flush_wait","Wait for GPU flush",m_VRSettings.ExtraSets.bFlushGPUWait);
    c.choice(L"av.sync_mode",L"Synchronization mode",s.m_VRSettings.ExtraSets.iSynchronizeMode==SYNCHRONIZE_VIDEO?0:1,d.m_VRSettings.ExtraSets.iSynchronizeMode==SYNCHRONIZE_VIDEO?0:1,{L"Video",L"Nearest"},[&s,frame](int v){s.m_VRSettings.ExtraSets.iSynchronizeMode=v?SYNCHRONIZE_NEAREST:SYNCHRONIZE_VIDEO;if(frame)frame->ApplyExraRendererSettings();return CString();});
    AV_DEC("cycle_delta","Cycle delta",m_VRSettings.ExtraSets.dCycleDelta,-10000,10000);
    AV_DEC("sync_offset","Target sync offset",m_VRSettings.ExtraSets.dTargetSyncOffset,-10000,10000);
    AV_DEC("sync_limit","Control limit",m_VRSettings.ExtraSets.dControlLimit,-10000,10000);
    c.group=L"Fullscreen";
    AV_NUM("bars_timeout","Controls timeout (seconds)",nShowBarsWhenFullScreenTimeOut,-1,10);
    AV_NUM("display_delay","Display mode change delay (seconds)",iDMChangeDelay,0,9).help = L"Wait before resuming playback while the display switches modes.";
    AV_BOOL("default_mode","Apply default display mode",fullScreenModes.bApplyDefault);
    // The selected display owns its ordered set of frame-rate rules.
    {
        struct Monitor { CString name,id,label; };
        std::vector<Monitor> monitors{{L"Current",L"",L"Current display"}};
        DISPLAY_DEVICEW adapter={sizeof(adapter)};
        for(DWORD a=0;EnumDisplayDevicesW(nullptr,a,&adapter,0);++a) {
            DISPLAY_DEVICEW monitor={sizeof(monitor)};
            for(DWORD m=0;EnumDisplayDevicesW(adapter.DeviceName,m,&monitor,0);++m) {
                if(!(monitor.StateFlags&DISPLAY_DEVICE_ACTIVE) || (monitor.StateFlags&DISPLAY_DEVICE_MIRRORING_DRIVER))continue;
                CString raw(monitor.DeviceID), id; int first=raw.Find(L'\\');int last=first<0?-1:raw.Find(L'\\',first+1);
                if(first>=0 && last>first)id=raw.Mid(first+1,last-first-1);
                if(!id.IsEmpty())monitors.push_back({adapter.DeviceName,id,monitor.DeviceString});
                monitor={sizeof(monitor)};
            }
            adapter={sizeof(adapter)};
        }
        MONITORINFOEXW info={}; info.cbSize=sizeof(info);
        HWND ui = canopy_player_window();
        if (!IsWindow(ui) && frame) ui = frame->GetSafeHwnd();
        if (GetMonitorInfoW(MonitorFromWindow(ui, MONITOR_DEFAULTTONEAREST), &info)) {
            for (size_t i=1; i<monitors.size(); ++i) {
                if (monitors[i].name == info.szDevice) { monitors[0].id=monitors[i].id; break; }
            }
        }
        auto findMonitor=[&](const CString& name,const CString& id){for(size_t i=0;i<monitors.size();++i)if(monitors[i].name==name && (id.IsEmpty() || monitors[i].id==id))return int(i);monitors.push_back({name,id,L"Unavailable: "+name});return int(monitors.size()-1);};
        int current=findMonitor(s.strFullScreenMonitor,s.strFullScreenMonitorID),factory=findMonitor(d.strFullScreenMonitor,d.strFullScreenMonitorID);
        Catalog::Labels ml;for(auto& m:monitors)ml.push_back(m.label);
        c.choice(L"av.monitor",L"Fullscreen display",current,factory,ml,[&s,monitors](int v){s.strFullScreenMonitor=monitors[v].name;s.strFullScreenMonitorID=v?monitors[v].id:L"";return CString();});
        CString monitorId=current==0?monitors[0].id:s.strFullScreenMonitorID;
        auto locate=[&s,monitorId]() -> fullScreenRes* {for(auto& x:s.fullScreenModes.res)if(x.monitorId==monitorId)return &x;return nullptr;};
        std::vector<dispmode> modes;
        DEVMODEW dm={};dm.dmSize=sizeof(dm);
        const wchar_t* display=s.strFullScreenMonitor==L"Current"?(info.szDevice[0]?info.szDevice:nullptr):s.strFullScreenMonitor.GetString();
        for(DWORD n=0;EnumDisplaySettingsW(display,n,&dm);++n) {
            if(dm.dmBitsPerPel!=32||dm.dmPelsWidth<720||dm.dmPelsHeight<480)continue;
            dispmode mode;mode.bValid=true;mode.size=CSize(dm.dmPelsWidth,dm.dmPelsHeight);mode.bpp=dm.dmBitsPerPel;mode.freq=dm.dmDisplayFrequency;mode.dmDisplayFlags=dm.dmDisplayFlags;
            if(std::find(modes.begin(),modes.end(),mode)==modes.end())modes.push_back(mode);
        }
        std::sort(modes.begin(),modes.end());
        DEVMODEW currentMode={}; currentMode.dmSize=sizeof(currentMode);
        dispmode chosen;
        if(EnumDisplaySettingsW(display,ENUM_CURRENT_SETTINGS,&currentMode)) {
            chosen.bValid=true; chosen.size=CSize(currentMode.dmPelsWidth,currentMode.dmPelsHeight);
            chosen.bpp=currentMode.dmBitsPerPel; chosen.freq=currentMode.dmDisplayFrequency; chosen.dmDisplayFlags=currentMode.dmDisplayFlags;
        } else if(!modes.empty()) chosen=modes.front();
        std::vector<fpsmode> defaults;
        if(chosen.bValid) {
            fpsmode rule;rule.bValid=true;rule.bChecked=true;rule.dmFSRes=chosen;defaults.push_back(rule);
            const double ranges[][2]={{23.400,23.988},{23.988,24.500},{24.500,25.500},{29.500,29.985},{29.985,30.500},{49.500,50.500},{59.500,59.970},{59.970,60.500},{99.500,100.500},{119.500,119.940},{119.940,120.500}};
            for(const auto& range:ranges){rule.vfr_from=range[0];rule.vfr_to=range[1];defaults.push_back(rule);}
        }
        auto ensure=[&s,monitorId,defaults,locate]() -> fullScreenRes* {
            if(auto* existing=locate()) {if(existing->dmFullscreenRes.empty())existing->dmFullscreenRes=defaults;return existing;}
            if(defaults.empty())return nullptr;
            if(s.fullScreenModes.res.size()>=MaxMonitorId)s.fullScreenModes.res.erase(s.fullScreenModes.res.begin());
            s.fullScreenModes.res.push_back({defaults,monitorId});return &s.fullScreenModes.res.back();
        };
        c.group=L"Fullscreen";
        c.choice(L"av.auto_mode",L"Automatic display mode",s.fullScreenModes.bEnabled,d.fullScreenModes.bEnabled,{L"Disabled",L"In fullscreen",L"Before playback starts"},[&s,ensure](int v){if(v && !ensure())return CString(L"No display modes are available for this monitor.");s.fullScreenModes.bEnabled=v;return CString();});
        auto* existing=locate();
        std::vector<fpsmode> visible=existing&&!existing->dmFullscreenRes.empty()?existing->dmFullscreenRes:defaults;
        c.group=L"Fullscreen › Display rules";
        c.action(L"av.rule_add",L"Add frame-rate rule",false,[ensure,chosen](){
            auto* list=ensure();if(!list)return CString(L"No display modes are available for this monitor.");
            if(list->dmFullscreenRes.size()>=MaxFullScreenModes)return CString(L"The rule limit has been reached.");
            fpsmode rule;rule.bValid=true;rule.bChecked=true;rule.dmFSRes=chosen;list->dmFullscreenRes.push_back(rule);return CString();
        });
        for(size_t n=0;n<visible.size();++n) {
            auto rule=visible[n];CString group,id;if(n==0)group=L"Fullscreen › Display rules › Default";else group.Format(L"Fullscreen › Display rules › Rule %zu",n);c.group=group;
            auto get=[ensure,n]() -> fpsmode* {auto* l=ensure();return l&&n<l->dmFullscreenRes.size()?&l->dmFullscreenRes[n]:nullptr;};
            id.Format(L"av.rule_%zu_enabled",n);c.toggle(id,L"Enabled",rule.bChecked,false,[get](bool v){if(auto* r=get()){r->bChecked=v;return CString();}return CString(L"Rule no longer exists.");});
            if(n) { id.Format(L"av.rule_%zu_from",n);c.decimal(id,L"Frame rate from",rule.vfr_from,0,0,1000,[get](double v){if(auto* r=get()){if(v>r->vfr_to && r->vfr_to>0)return CString(L"Start must not exceed end.");r->vfr_from=v;return CString();}return CString(L"Rule no longer exists.");});
            id.Format(L"av.rule_%zu_to",n);c.decimal(id,L"Frame rate to",rule.vfr_to,0,0,1000,[get](double v){if(auto* r=get()){if(v<r->vfr_from)return CString(L"End must not be below start.");r->vfr_to=v;return CString();}return CString(L"Rule no longer exists.");});
            } auto choices=modes;auto it=std::find(choices.begin(),choices.end(),rule.dmFSRes);if(it==choices.end()){choices.push_back(rule.dmFSRes);it=std::prev(choices.end());}int selected=int(it-choices.begin());Catalog::Labels names;
            for(auto& mode:choices){CString label;label.Format(L"%d × %d, %d Hz, %d-bit%s",mode.size.cx,mode.size.cy,mode.freq,mode.bpp,(mode.dmDisplayFlags&DM_INTERLACED)?L" interlaced":L"");names.push_back(label);}
            id.Format(L"av.rule_%zu_mode",n);c.choice(id,L"Display mode",selected,selected,names,[get,choices](int v){if(auto* r=get()){r->dmFSRes=choices[v];r->bValid=true;return CString();}return CString(L"Rule no longer exists.");});
            if(n) { id.Format(L"av.rule_%zu_remove",n);c.action(id,L"Remove rule",false,[ensure,n](){if(auto* l=ensure();l&&n<l->dmFullscreenRes.size()){l->dmFullscreenRes.erase(l->dmFullscreenRes.begin()+n);return CString();}return CString(L"Rule no longer exists.");});
            if(n>1){id.Format(L"av.rule_%zu_up",n);c.action(id,L"Move up",false,[ensure,n](){if(auto* l=ensure();l&&n<l->dmFullscreenRes.size()){std::swap(l->dmFullscreenRes[n],l->dmFullscreenRes[n-1]);return CString();}return CString(L"Rule no longer exists.");});}
            if(n+1<visible.size()){id.Format(L"av.rule_%zu_down",n);c.action(id,L"Move down",false,[ensure,n](){if(auto* l=ensure();l&&n+1<l->dmFullscreenRes.size()){std::swap(l->dmFullscreenRes[n],l->dmFullscreenRes[n+1]);return CString();}return CString(L"Rule no longer exists.");});}
            }
        }
    }

    // Select renderers by their DirectShow moniker, retaining unavailable choices.
    c.group=L"Audio";
    {
        Catalog::Labels labels{L"MPC Audio Renderer",L"DirectSound: system default"};
        std::vector<CString> values{AUDRNDT_MPC,L""};
        BeginEnumSysDev(CLSID_AudioRendererCategory, moniker) {
            CComPtr<IPropertyBag> bag;
            if (FAILED(moniker->BindToStorage(nullptr,nullptr,IID_IPropertyBag,(void**)&bag))) continue;
            CComVariant wave, name, guid;
            if (bag->Read(CComBSTR(L"WaveOutId"),&wave,nullptr)==S_OK) continue;
            if (bag->Read(CComBSTR(L"FriendlyName"),&name,nullptr)!=S_OK || name.vt!=VT_BSTR) continue;
            if (bag->Read(CComBSTR(L"DSGuid"),&guid,nullptr)==S_OK && guid.vt==VT_BSTR && CString(guid.bstrVal)==L"{00000000-0000-0000-0000-000000000000}") continue;
            LPOLESTR display=nullptr;
            if (FAILED(moniker->GetDisplayName(nullptr,nullptr,&display))) continue;
            labels.emplace_back(name.bstrVal); values.emplace_back(display); CoTaskMemFree(display);
        } EndEnumSysDev;
        labels.emplace_back(L"Null audio renderer (any)"); values.emplace_back(AUDRNDT_NULL_COMP);
        labels.emplace_back(L"Null audio renderer (uncompressed)"); values.emplace_back(AUDRNDT_NULL_UNCOMP);
        auto add = [&](const wchar_t* id, const wchar_t* title, CString CAppSettings::*member, bool secondary) {
            Catalog::Labels ls;
            std::vector<CString> vs;
            for (size_t i = 0; i < values.size(); ++i) {
                if (secondary && values[i] == s.strAudioRendererDisplayName) continue;
                ls.push_back(labels[i]);
                vs.push_back(values[i]);
            }
            auto idx = [&](const CString& value) {
                if (secondary && value == s.strAudioRendererDisplayName) return 0;
                auto it = std::find(vs.begin(), vs.end(), value);
                if (it != vs.end()) return int(it - vs.begin());
                ls.push_back(L"Unavailable: " + value);
                vs.push_back(value);
                return int(vs.size() - 1);
            };
            int current = idx(s.*member), factory = idx(d.*member);
            c.choice(id, title, current, factory, ls, [&s, member, secondary, vs](int v) {
                if (secondary && vs[v] == s.strAudioRendererDisplayName)
                    return CString(L"Choose a different renderer for the second output.");
                s.*member = vs[v];
                if (s.fDualAudioOutput) canopy_distinct_audio_outputs(s);
                return CString();
            }).help = L"Takes effect when playback is reopened.";
        };
        add(L"av.audio_renderer", L"Audio renderer", &CAppSettings::strAudioRendererDisplayName, false);
        add(L"av.audio_renderer2", L"Second audio renderer", &CAppSettings::strAudioRendererDisplayName2, true);
        c.number(L"av.volume",L"Volume",s.nVolume,d.nVolume,0,100,[&s,frame](int v){s.nVolume=v;if(frame)frame->m_wndToolBar.Volume=v;return CString();});
    }

    c.action(L"av.audio_properties",L"Audio renderer properties",false,[&s,frame](){
        if(s.strAudioRendererDisplayName==AUDRNDT_MPC)return CString(L"The built-in renderer has no third-party property page.");
        CComPtr<IBaseFilter> filter;
        BeginEnumSysDev(CLSID_AudioRendererCategory, moniker) {
            LPOLESTR name=nullptr;if(FAILED(moniker->GetDisplayName(nullptr,nullptr,&name)))continue;
            bool match=s.strAudioRendererDisplayName==name;CoTaskMemFree(name);if(!match)continue;
            moniker->BindToObject(nullptr,nullptr,IID_PPV_ARGS(&filter));break;
        } EndEnumSysDev;
        CComQIPtr<ISpecifyPropertyPages> pages=filter;if(!pages)return CString(L"Renderer properties are unavailable.");
        CAUUID ids={};if(FAILED(pages->GetPages(&ids)))return CString(L"Could not obtain renderer properties.");IUnknown* object=filter;HRESULT hr=OleCreatePropertyFrame(frame?frame->GetSafeHwnd():nullptr,0,0,L"Audio renderer properties",1,&object,ids.cElems,ids.pElems,0,0,nullptr);CoTaskMemFree(ids.pElems);return FAILED(hr)?CString(L"Could not open renderer properties."):CString();
    });

    c.group=L"Audio › MPC Audio Renderer";
    {
        CComQIPtr<IMpcAudioRendererFilter> renderer;
        if(c.activeFilter) renderer=c.activeFilter; else if(frame && frame->m_pGB) renderer=FindFilter(CLSID_MpcAudioRenderer,frame->m_pGB);
        if(!renderer && !c.activeFilter) {
            HRESULT hr=S_OK; CUnknown* instance=CreateInstance<CMpcAudioRenderer>(nullptr,&hr);
            if(instance) { CComPtr<IUnknown> unknown=(IUnknown*)(INonDelegatingUnknown*)instance; if(SUCCEEDED(hr))renderer=unknown; }
        }
        if(renderer) {
            if (c.activeFilter) {
                c.group=L"Audio › MPC Audio Renderer › Status";
                auto status=[&c](const wchar_t* id,const wchar_t* label,CString value) {
                    c.text(id,label,value,value,[](CString){return CString(L"Status is read-only.");}).disabled=L"Status is read-only.";
                };
                status(L"av.mar_status.device",L"Current device",renderer->GetCurrentDeviceName());
                CString mode;
                switch (renderer->GetMode()) {
                    case MODE_WASAPI_SHARED: mode=L"WASAPI shared"; break;
                    case MODE_WASAPI_EXCLUSIVE: mode=L"WASAPI exclusive"; break;
                    case MODE_WASAPI_EXCLUSIVE_BITSTREAM: mode=L"WASAPI exclusive bitstream"; break;
                    default: mode=L"Unavailable"; break;
                }
                status(L"av.mar_status.mode",L"Current output mode",mode);
                WAVEFORMATEX *input=nullptr,*output=nullptr;
                if (SUCCEEDED(renderer->GetStatus(&input,&output))) {
                    auto describe=[](const WAVEFORMATEX* w) { CString text; if (w) text.Format(L"%u channels, %u Hz, %u-bit (0x%04X)",w->nChannels,w->nSamplesPerSec,w->wBitsPerSample,w->wFormatTag); else text=L"Unavailable"; return text; };
                    status(L"av.mar_status.input",L"Input format",describe(input));
                    status(L"av.mar_status.output",L"Output format",describe(output));
                }
                c.group=L"Audio › MPC Audio Renderer";
            }
            auto apply=[renderer](HRESULT hr) {if(FAILED(hr))return CString(L"The audio renderer rejected the setting.");return FAILED(renderer->Apply())?CString(L"The audio renderer could not save its settings."):CString();};
            AudioDevices::deviceList_t devices;AudioDevices::GetActiveAudioDevices(nullptr,&devices,nullptr,TRUE);
            CString deviceId,deviceName;renderer->GetDeviceId(deviceId,deviceName);
            if(devices.empty())devices.push_back({L"System default",L""});
            auto it=std::find_if(devices.begin(),devices.end(),[&](const auto& device){return device.deviceId==deviceId;});
            bool unavailable=it==devices.end();
            if(unavailable){devices.push_back({deviceName,deviceId});it=std::prev(devices.end());}
            int current=int(it-devices.begin());Catalog::Labels labels;for(auto& device:devices)labels.push_back(device.deviceName);if(unavailable)labels.back()=L"Unavailable: "+deviceName;
            c.choice(L"av.mar_device",L"Sound device",current,0,labels,[renderer,apply,devices](int v){return apply(renderer->SetDeviceId(devices[v].deviceId,devices[v].deviceName));});
            c.choice(L"av.mar_mode",L"WASAPI mode",renderer->GetWasapiMode(),MODE_WASAPI_SHARED,{L"Shared",L"Exclusive"},[renderer,apply](int v){return apply(renderer->SetWasapiMode(v));});
            c.choice(L"av.mar_method",L"WASAPI method",renderer->GetWasapiMethod(),EVENT,{L"Event",L"Push"},[renderer,apply](int v){return apply(renderer->SetWasapiMethod(v));});
            int period=renderer->GetDevicePeriod();int periodIndex=period==50?1:period==100?2:0;
            c.choice(L"av.mar_period",L"Device period",periodIndex,1,{L"Default",L"50 ms",L"100 ms"},[renderer,apply](int v){const int values[]={0,50,100};return apply(renderer->SetDevicePeriod(values[v]));});
#define MAR_BOOL(id,label,get,set,def) c.toggle(L"av.mar_" L##id,L##label,!!renderer->get(),def,[renderer,apply](bool v){return apply(renderer->set(v));})
            MAR_BOOL("bit_exact","Bit-exact output",GetBitExactOutput,SetBitExactOutput,true).disabled=renderer->GetWasapiMode()!=MODE_WASAPI_EXCLUSIVE?L"Requires exclusive mode.":L"";
            MAR_BOOL("system_layout","Use system channel layout",GetSystemLayoutChannels,SetSystemLayoutChannels,true).disabled=renderer->GetWasapiMode()!=MODE_WASAPI_EXCLUSIVE||!renderer->GetBitExactOutput()?L"Requires bit-exact output in exclusive mode.":L"";
            MAR_BOOL("alternate_check","Alternative format check",GetAltCheckFormat,SetAltCheckFormat,false).disabled=renderer->GetWasapiMode()!=MODE_WASAPI_EXCLUSIVE||!renderer->GetBitExactOutput()?L"Requires bit-exact output in exclusive mode.":L"";
            MAR_BOOL("release_idle","Release device when idle",GetReleaseDeviceIdle,SetReleaseDeviceIdle,true).disabled=renderer->GetPauseKeepActive()?L"Disable keep active while paused first.":L"";
            MAR_BOOL("crossfeed","Crossfeed",GetCrossFeed,SetCrossFeed,false);
            MAR_BOOL("dummy_channels","Dummy channels",GetDummyChannels,SetDummyChannels,false);
            MAR_BOOL("pause_active","Keep device active while paused",GetPauseKeepActive,SetPauseKeepActive,false).disabled=renderer->GetReleaseDeviceIdle()?L"Disable release device when idle first.":L"";
#undef MAR_BOOL
            c.action(L"av.mar_reset",L"Reset renderer settings",false,[renderer,apply](){
                renderer->SetWasapiMode(MODE_WASAPI_SHARED);renderer->SetWasapiMethod(EVENT);renderer->SetDevicePeriod(50);
                renderer->SetBitExactOutput(TRUE);renderer->SetSystemLayoutChannels(TRUE);renderer->SetAltCheckFormat(FALSE);
                renderer->SetReleaseDeviceIdle(TRUE);renderer->SetCrossFeed(FALSE);renderer->SetDummyChannels(FALSE);return apply(renderer->SetPauseKeepActive(FALSE));
            });
        }
    }

    c.group=L"Processing";
#define AUDIO_DEC(id,label,field,lo,hi) c.decimal(L"av." L##id,L##label,s.field,d.field,lo,hi,[&s](double v){s.field=v;canopy_apply_audio();return CString();})
    AUDIO_DEC("center","Center level (dB)",dAudioCenter_dB,APP_AUDIOLEVEL_MIN,APP_AUDIOLEVEL_MAX);
    AUDIO_DEC("surround","Surround level (dB)",dAudioSurround_dB,APP_AUDIOLEVEL_MIN,APP_AUDIOLEVEL_MAX);
    AUDIO_DEC("gain","Gain (dB)",dAudioGain_dB,APP_AUDIOGAIN_MIN,APP_AUDIOGAIN_MAX);
#undef AUDIO_DEC
    c.toggle(L"av.filters",L"Audio filters",s.bAudioFilters,d.bAudioFilters,[&s](bool v){s.bAudioFilters=v;canopy_apply_audio();return CString();});
    {
        const CString filter(s.strAudioFilter1);
        const int split = filter.Find(L'=');
        const CString name = split < 0 ? filter : filter.Left(split);
        const CString args = split < 0 ? CString() : filter.Mid(split + 1);
        const bool compand = !name.CompareNoCase(L"compand");
        Catalog::Labels filters{L"None", L"compand"};
        if (!compand && !name.IsEmpty()) filters.push_back(L"Unavailable: " + name);
        c.choice(L"av.filter_name", L"Audio filter", name.IsEmpty() ? 0 : compand ? 1 : 2, 0, filters,
            [&s, compand](int v) {
                if (v == 0) s.strAudioFilter1.Empty();
                if (v == 1 && !compand) s.strAudioFilter1 = "compand=";
                canopy_apply_audio();
                return CString();
            });
        auto& arguments = c.text(L"av.filter", L"Filter arguments", args, L"", [&s](CString v) {
            s.strAudioFilter1 = CStringA("compand=") + CStringA(v);
            canopy_apply_audio();
            return CString();
        });
        arguments.help = L"Enter compand arguments or use the compand preset.";
        if (!compand) arguments.disabled = L"Select compand as the audio filter first.";
    }
    c.toggle(L"av.filters_nonstereo",L"Do not apply filters to stereo",s.bAudioFiltersNotForStereo,d.bAudioFiltersNotForStereo,[&s](bool v){s.bAudioFiltersNotForStereo=v;canopy_apply_audio();return CString();});
    for (const auto& item : std::vector<std::pair<int,CString>>{{SFMT_INT16,L"16-bit integer"},{SFMT_INT24,L"24-bit integer"},{SFMT_INT32,L"32-bit integer"},{SFMT_FLOAT,L"Floating point"}}) {
        int bit=item.first; CString id;id.Format(L"av.sample_%d",bit);
        c.toggle(id,item.second,(s.iAudioSampleFormats&bit)!=0,(d.iAudioSampleFormats&bit)!=0,[&s,bit](bool v){int next=v?s.iAudioSampleFormats|bit:s.iAudioSampleFormats&~bit;if(!next)return CString(L"At least one sample format is required.");s.iAudioSampleFormats=next;canopy_apply_audio();return CString();});
    }
    c.action(L"av.compand_preset",L"Compand filter preset",false,[&s](){s.strAudioFilter1=compand_preset;canopy_apply_audio();return CString();});
    c.action(L"av.stereo_preset",L"Stereo speakers preset",false,[&s](){s.bAudioMixer=true;s.nAudioMixerLayout=SPK_STEREO;s.bAudioStereoFromDecoder=false;s.bAudioBassRedirect=false;s.dAudioCenter_dB=0;s.dAudioSurround_dB=0;s.dAudioGain_dB=0;s.bAudioAutoVolumeControl=false;s.bAudioFilters=true;s.strAudioFilter1=compand_preset;s.bAudioFiltersNotForStereo=true;canopy_apply_audio();return CString();});
    c.action(L"av.processing_default",L"Reset processing defaults",false,[&s](){s.bAudioMixer=false;s.nAudioMixerLayout=SPK_STEREO;s.bAudioStereoFromDecoder=false;s.bAudioBassRedirect=false;s.dAudioCenter_dB=0;s.dAudioSurround_dB=0;s.dAudioGain_dB=0;s.bAudioAutoVolumeControl=false;s.bAudioNormBoost=true;s.iAudioNormLevel=75;s.iAudioNormRealeaseTime=8;s.bAudioFilters=false;s.strAudioFilter1.Empty();s.bAudioFiltersNotForStereo=false;s.iAudioSampleFormats=SFMT_MASK;s.bAudioTimeShift=false;canopy_apply_audio();return CString();});

#undef AV_BOOL
#undef AV_NUM
#undef AV_DEC
#undef AV_CHOICE
}











