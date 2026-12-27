#include "stdafx.h"
#include "MainFrm.h"
#include "catalog.h"
#include "DSUtil/SysVersion.h"
#include "filters/transform/MPCVideoDec/MPCVideoDec.h"
#include "filters/transform/MPCVideoDec/DxgiUtils.h"
extern "C" {
#include <ExtLib/ffmpeg/libavcodec/defs.h>
}

struct CatalogAV {
    static IGraphBuilder* graph(CMainFrame* frame) { return frame ? frame->m_pGB.p : nullptr; }
};

void catalog_videodec(Catalog& c)
{
    CComQIPtr<IMPCVideoDecFilter> decoder;
    if (c.activeFilter) decoder=c.activeFilter; else if (auto graph = CatalogAV::graph(c.frame)) decoder=FindFilter(__uuidof(CMPCVideoDecFilter),graph);
    if(!decoder && !c.activeFilter) {
        HRESULT hr=S_OK;CUnknown* instance=CreateInstance<CMPCVideoDecFilter>(nullptr,&hr);
        if(instance){CComPtr<IUnknown> owner=(IUnknown*)(INonDelegatingUnknown*)instance;if(SUCCEEDED(hr))decoder=owner;}
    }
    if(!decoder)return;
    auto save=[decoder](HRESULT hr,int refresh=0){
        if(FAILED(hr))return CString(L"The video decoder rejected this setting.");
        if(refresh && FAILED(decoder->SetSwRefresh(refresh)))return CString(L"The video decoder could not refresh its output.");
        return FAILED(decoder->SaveSettings())?CString(L"The video decoder could not save its settings."):CString();
    };
    c.group=L"Internal filters › Video decoder";
    c.number(L"videodec.threads",L"Decoding threads (0 = automatic)",decoder->GetThreadNumber(),0,0,16,[decoder,save](int v){return save(decoder->SetThreadNumber(v));});
    c.choice(L"videodec.scan",L"Scan type",decoder->GetScanType(),SCAN_AUTO,{L"Automatic",L"Top field first",L"Bottom field first",L"Progressive"},[decoder,save](int v){return save(decoder->SetScanType((MPC_SCAN_TYPE)v));});
    c.choice(L"videodec.aspect",L"Read aspect ratio from stream",decoder->GetARMode(),2,{L"Disabled",L"Enabled",L"Automatic"},[decoder,save](int v){return save(decoder->SetARMode(v));});
    c.toggle(L"videodec.skip_b",L"Skip non-reference frames",decoder->GetDiscardMode()==AVDISCARD_NONREF,false,[decoder,save](bool v){return save(decoder->SetDiscardMode(v?AVDISCARD_NONREF:AVDISCARD_DEFAULT));});
    c.group=L"Internal filters › Video decoder › Hardware";
    const wchar_t* hwNames[]={L"MPEG-2",L"WMV3",L"VC-1",L"H.264",L"HEVC",L"VP9",L"AV1"};
    for(int i=0;i<HWCodec_count;i++){CString id;id.Format(L"videodec.hw.%d",i);auto codec=(MPCHwCodec)i;c.toggle(id,hwNames[i],decoder->GetHwCodec(codec),true,[decoder,save,codec](bool v){return save(decoder->SetHwCodec(codec,v));});}
    c.choice(L"videodec.hw_backend",L"Preferred hardware decoder",decoder->GetHwDecoder(),SysVersion::IsWin8orLater()?HWDec_D3D11:HWDec_DXVA2,{L"DXVA2",L"D3D11, DXVA2",L"D3D11 copy-back",L"D3D12 copy-back",L"NVDEC (Nvidia)"},[decoder,save](int v){return save(decoder->SetHwDecoder(v));});
    c.choice(L"videodec.dxva_check",L"DXVA compatibility checks",decoder->GetDXVACheckCompatibility(),1,{L"Full checks",L"Skip level check",L"Skip reference frame check",L"Skip all checks"},[decoder,save](int v){return save(decoder->SetDXVACheckCompatibility(v));});
    c.toggle(L"videodec.dxva_sd",L"Disable DXVA for SD H.264",decoder->GetDXVA_SD()!=0,false,[decoder,save](bool v){return save(decoder->SetDXVA_SD(v));});
    {
        std::vector<MPC_ADAPTER_ID> ids{{0,0}};Catalog::Labels names{L"Automatic"};
        std::list<DXGI_ADAPTER_DESC> adapters;
        if(SUCCEEDED(GetDxgiAdapters(adapters)))for(const auto& adapter:adapters){ids.push_back({adapter.VendorId,adapter.DeviceId});names.emplace_back(adapter.Description);}
        MPC_ADAPTER_ID selected={};decoder->GetD3D11Adapter(&selected);
        auto it=std::find_if(ids.begin(),ids.end(),[&](const auto& a){return a.VendorId==selected.VendorId&&a.DeviceId==selected.DeviceId;});
        if(it==ids.end()){CString name;name.Format(L"Unavailable (%04X:%04X)",selected.VendorId,selected.DeviceId);ids.push_back(selected);names.push_back(name);it=std::prev(ids.end());}
        int index=int(it-ids.begin());
        auto& row=c.choice(L"videodec.adapter",L"Hardware adapter",index,0,names,[decoder,save,ids](int v){return save(decoder->SetD3D11Adapter(ids[v].VendorId,ids[v].DeviceId));});
        if(decoder->GetHwDecoder()!=HWDec_D3D11cb && decoder->GetHwDecoder()!=HWDec_D3D12cb)row.disabled=L"Requires a copy-back hardware decoder.";
    }
    c.group=L"Internal filters › Video decoder › Output formats";
    const wchar_t* formats[]={L"NV12",L"YV12",L"YUY2",L"YV16",L"AYUV",L"YV24",L"P010",L"P210",L"Y410",L"P016",L"P216",L"Y416",L"YUV444P16",L"RGB32",L"RGB48"};
    for(int i=0;i<PixFmt_count;i++){
        auto format=(MPCPixelFormat)i;CString id;id.Format(L"videodec.format.%d",i);bool factory=i!=PixFmt_AYUV&&i!=PixFmt_YUV444P16&&i!=PixFmt_RGB48;
        c.toggle(id,formats[i],decoder->GetSwPixelFormat(format),factory,[decoder,save,format](bool v){return save(decoder->SetSwPixelFormat(format,v),2);});
    }
    c.toggle(L"videodec.rgb_convert",L"Convert to RGB",decoder->GetSwConvertToRGB(),false,[decoder,save](bool v){return save(decoder->SetSwConvertToRGB(v),2);});
    auto& levels=c.choice(L"videodec.rgb_levels",L"RGB levels",decoder->GetSwRGBLevels(),0,{L"PC (0–255)",L"TV (16–235)"},[decoder,save](int v){return save(decoder->SetSwRGBLevels(v),1);});
    if(!decoder->GetSwConvertToRGB())levels.disabled=L"Enable RGB conversion first.";
    c.group=L"Internal filters › Video decoder › Status";
    const struct { MPCInfo info; const wchar_t* id; const wchar_t* label; } status[]={
        {INFO_MPCVersion,L"videodec.status.version",L"Decoder version"},
        {INFO_InputFormat,L"videodec.status.input",L"Input format"},
        {INFO_FrameSize,L"videodec.status.frame",L"Frame size"},
        {INFO_OutputFormat,L"videodec.status.output",L"Output format"},
        {INFO_GraphicsAdapter,L"videodec.status.gpu",L"Graphics adapter"}
    };
    for(const auto& item:status) {
        CString value=decoder->GetInformation(item.info);
        c.text(item.id,item.label,value,value,[](CString){return CString(L"Status is read-only.");}).disabled=L"Status is read-only.";
    }
    c.group=L"Internal filters › Video decoder";
    c.action(L"videodec.reset",L"Reset video decoder settings",false,[decoder,save](){
        decoder->SetThreadNumber(0);decoder->SetScanType(SCAN_AUTO);decoder->SetARMode(2);decoder->SetDiscardMode(AVDISCARD_DEFAULT);
        for(int i=0;i<HWCodec_count;i++)decoder->SetHwCodec((MPCHwCodec)i,true);
        decoder->SetHwDecoder(SysVersion::IsWin8orLater()?HWDec_D3D11:HWDec_DXVA2);decoder->SetD3D11Adapter(0,0);
        decoder->SetDXVACheckCompatibility(1);decoder->SetDXVA_SD(0);
        for(int i=0;i<PixFmt_count;i++)decoder->SetSwPixelFormat((MPCPixelFormat)i,i!=PixFmt_AYUV&&i!=PixFmt_YUV444P16&&i!=PixFmt_RGB48);
        decoder->SetSwConvertToRGB(false);decoder->SetSwRGBLevels(0);return save(S_OK,2);
    });
}
