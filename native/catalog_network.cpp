#include "stdafx.h"
#include "MainFrm.h"
#include "catalog.h"
#include "settings_dialogs.h"
#include "WebServer.h"
#include "DSUtil/HTTPAsync.h"
#include "DSUtil/FileHandle.h"
#include <ks.h>
#include <ksmedia.h>
#include <bdatypes.h>
#include <bdamedia.h>
#include <bdaiface.h>

namespace {
struct Country { int code; const wchar_t* name; };
static const Country countries[] = {
    {1, L"USA (NTSC M)"},
    {2, L"Canada (NTSC M)"},
    {7, L"Russia (SECAM D)"},
    {20, L"Egypt (SECAM B)"},
    {27, L"South Africa (PAL I)"},
    {30, L"Greece (SECAM B)"},
    {31, L"Netherlands (PAL B)"},
    {32, L"Belgium (PAL B)"},
    {33, L"France (SECAM L)"},
    {34, L"Spain (PAL B)"},
    {36, L"Hungary (PAL B)"},
    {39, L"Italy (PAL B)"},
    {39, L"Vatican City (PAL B)"},
    {40, L"Romania (PAL D)"},
    {41, L"Switzerland (PAL B)"},
    {41, L"Liechtenstein (PAL B)"},
    {43, L"Austria (PAL B)"},
    {44, L"United Kingdom (PAL I)"},
    {45, L"Denmark (PAL B)"},
    {46, L"Sweden (PAL B)"},
    {47, L"Norway (PAL B)"},
    {48, L"Poland (PAL B)"},
    {49, L"Germany (PAL B)"},
    {51, L"Peru (NTSC M)"},
    {52, L"Mexico (NTSC M)"},
    {53, L"Cuba (NTSC M)"},
    {53, L"Guantanamo Bay (NTSC M)"},
    {54, L"Argentina (PAL N)"},
    {55, L"Brazil (PAL M)"},
    {56, L"Chile (NTSC M)"},
    {57, L"Colombia (NTSC M)"},
    {58, L"Bolivarian Republic of Venezuela (NTSC M)"},
    {60, L"Malaysia (PAL B)"},
    {61, L"Australia (PAL B)"},
    {62, L"Indonesia (PAL B)"},
    {63, L"Philippines (NTSC M)"},
    {64, L"New Zealand (PAL B)"},
    {65, L"Singapore (PAL B)"},
    {66, L"Thailand (PAL B)"},
    {81, L"Japan (NTSC M J)"},
    {82, L"Korea (South) (NTSC M)"},
    {84, L"Vietnam (NTSC M)"},
    {86, L"China (PAL D)"},
    {90, L"Turkey (PAL B)"},
    {91, L"India (PAL B)"},
    {92, L"Pakistan (PAL B)"},
    {93, L"Afghanistan (PAL B)"},
    {94, L"Sri Lanka (PAL B)"},
    {95, L"Myanmar (NTSC M)"},
    {98, L"Iran (SECAM B)"},
    {212, L"Morocco (SECAM B)"},
    {213, L"Algeria (PAL B)"},
    {216, L"Tunisia (SECAM B)"},
    {218, L"Libya (SECAM B)"},
    {220, L"Gambia (SECAM K)"},
    {221, L"Senegal Republic (SECAM K)"},
    {222, L"Mauritania (SECAM B)"},
    {223, L"Mali (SECAM K)"},
    {224, L"Guinea (SECAM K)"},
    {225, L"Cote D'Ivoire (SECAM K)"},
    {226, L"Burkina Faso (SECAM K)"},
    {227, L"Niger (SECAM K)"},
    {228, L"Togo (SECAM K)"},
    {229, L"Benin (SECAM K)"},
    {230, L"Mauritius (SECAM B)"},
    {231, L"Liberia (PAL B)"},
    {232, L"Sierra Leone (PAL B)"},
    {233, L"Ghana (PAL B)"},
    {234, L"Nigeria (PAL B)"},
    {235, L"Chad (PAL B)"},
    {236, L"Central African Republic (PAL B)"},
    {237, L"Cameroon (PAL B)"},
    {238, L"Cape Verde Islands (NTSC M)"},
    {239, L"Sao Tome and Principe (PAL B)"},
    {240, L"Equatorial Guinea (SECAM B)"},
    {241, L"Gabon (SECAM K)"},
    {242, L"Congo (SECAM D)"},
    {243, L"Congo(DRC) (SECAM K)"},
    {244, L"Angola (PAL I)"},
    {245, L"Guinea-Bissau (NTSC M)"},
    {246, L"Diego Garcia (NTSC M)"},
    {247, L"Ascension Island (NTSC M)"},
    {248, L"Seychelles Islands (PAL B)"},
    {249, L"Sudan (PAL B)"},
    {250, L"Rwanda (PAL B)"},
    {251, L"Ethiopia (PAL B)"},
    {252, L"Somalia (PAL B)"},
    {253, L"Djibouti (SECAM K)"},
    {254, L"Kenya (PAL B)"},
    {255, L"Tanzania (PAL B)"},
    {256, L"Uganda (PAL B)"},
    {257, L"Burundi (SECAM K)"},
    {258, L"Mozambique (PAL B)"},
    {260, L"Zambia (PAL B)"},
    {261, L"Madagascar (SECAM K)"},
    {262, L"Reunion Island (SECAM K)"},
    {263, L"Zimbabwe (PAL B)"},
    {264, L"Namibia (PAL I)"},
    {265, L"Malawi (NTSC M)"},
    {266, L"Lesotho (PAL I)"},
    {267, L"Botswana (SECAM K)"},
    {268, L"Swaziland (PAL B)"},
    {269, L"Mayotte Island (SECAM K)"},
    {290, L"St. Helena (NTSC M)"},
    {291, L"Eritrea (NTSC M)"},
    {297, L"Aruba (NTSC M)"},
    {298, L"Faroe Islands (PAL B)"},
    {299, L"Greenland (NTSC M)"},
    {350, L"Gibraltar (PAL B)"},
    {351, L"Portugal (PAL B)"},
    {352, L"Luxembourg (PAL B)"},
    {353, L"Ireland (PAL I)"},
    {354, L"Iceland (PAL B)"},
    {355, L"Albania (PAL B)"},
    {356, L"Malta (PAL B)"},
    {357, L"Cyprus (PAL B)"},
    {358, L"Finland (PAL B)"},
    {359, L"Bulgaria (SECAM D)"},
    {370, L"Lithuania (PAL B)"},
    {371, L"Latvia (SECAM D)"},
    {372, L"Estonia (PAL B)"},
    {373, L"Moldova (SECAM D)"},
    {374, L"Armenia (SECAM D)"},
    {375, L"Belarus (SECAM D)"},
    {376, L"Andorra (NTSC M)"},
    {377, L"Monaco (SECAM G)"},
    {378, L"San Marino (PAL B)"},
    {380, L"Ukraine (SECAM D)"},
    {381, L"Serbia and Montenegro (PAL B)"},
    {385, L"Croatia (PAL B)"},
    {386, L"Slovenia (PAL B)"},
    {387, L"Bosnia and Herzegovina (PAL B)"},
    {389, L"F.Y.R.O.M. (Former Yugoslav Republic of Macedonia) (PAL B)"},
    {420, L"Czech Republic (PAL D)"},
    {421, L"Slovak Republic (PAL B)"},
    {500, L"Falkland Islands (Islas Malvinas) (PAL I)"},
    {501, L"Belize (NTSC M)"},
    {502, L"Guatemala (NTSC M)"},
    {503, L"El Salvador (NTSC M)"},
    {504, L"Honduras (NTSC M)"},
    {505, L"Nicaragua (NTSC M)"},
    {506, L"Costa Rica (NTSC M)"},
    {507, L"Panama (NTSC M)"},
    {508, L"St. Pierre and Miquelon (SECAM K)"},
    {509, L"Haiti (NTSC M)"},
    {590, L"Guadeloupe (SECAM K)"},
    {591, L"Bolivia (PAL N)"},
    {592, L"Guyana (SECAM K)"},
    {593, L"Ecuador (NTSC M)"},
    {594, L"French Guiana (SECAM K)"},
    {595, L"Paraguay (PAL N)"},
    {596, L"Martinique (SECAM K)"},
    {597, L"Suriname (NTSC M)"},
    {598, L"Uruguay (PAL N)"},
    {599, L"Netherlands Antilles (NTSC M)"},
    {670, L"Saipan Island (NTSC M)"},
    {671, L"Guam (NTSC M)"},
    {672, L"Christmas Island (NTSC M)"},
    {672, L"Australian Antarctic Territory (NTSC M)"},
    {673, L"Brunei (PAL B)"},
    {674, L"Nauru (NTSC M)"},
    {675, L"Papua New Guinea (PAL B)"},
    {676, L"Tonga (NTSC M)"},
    {677, L"Solomon Islands (NTSC M)"},
    {678, L"Vanuatu (NTSC M)"},
    {679, L"Fiji Islands (NTSC M)"},
    {680, L"Palau (NTSC M)"},
    {681, L"Wallis and Futuna Islands (SECAM K)"},
    {682, L"Cook Islands (PAL B)"},
    {683, L"Niue (NTSC M)"},
    {684, L"Territory of American Samoa (NTSC M)"},
    {685, L"Samoa (PAL B)"},
    {686, L"Kiribati Republic (PAL B)"},
    {687, L"New Caledonia (SECAM K)"},
    {688, L"Tuvalu (NTSC M)"},
    {689, L"French Polynesia (SECAM K)"},
    {690, L"Tokelau (NTSC M)"},
    {691, L"Micronesia (NTSC M)"},
    {692, L"Marshall Islands (NTSC M)"},
    {850, L"Korea (North) (SECAM D)"},
    {852, L"Hong Kong SAR (PAL I)"},
    {853, L"Macao SAR (PAL I)"},
    {855, L"Cambodia (PAL B)"},
    {856, L"Laos (PAL B)"},
    {871, L"INMARSAT (Atlantic-East) (NTSC M)"},
    {872, L"INMARSAT (Pacific) (NTSC M)"},
    {873, L"INMARSAT (Indian) (NTSC M)"},
    {874, L"INMARSAT (Atlantic-West) (NTSC M)"},
    {880, L"Bangladesh (PAL B)"},
    {886, L"Taiwan (NTSC M)"},
    {960, L"Maldives (PAL B)"},
    {961, L"Lebanon (SECAM B)"},
    {962, L"Jordan (PAL B)"},
    {963, L"Syria (SECAM B)"},
    {964, L"Iraq (SECAM B)"},
    {965, L"Kuwait (PAL B)"},
    {966, L"Saudi Arabia (SECAM B)"},
    {967, L"Yemen (PAL B)"},
    {968, L"Oman (PAL B)"},
    {971, L"United Arab Emirates (PAL B)"},
    {972, L"Israel (PAL B)"},
    {973, L"Bahrain (PAL B)"},
    {974, L"Qatar (PAL B)"},
    {975, L"Bhutan (NTSC M)"},
    {976, L"Mongolia (SECAM D)"},
    {977, L"Nepal (PAL B)"},
    {994, L"Azerbaijan (SECAM D)"},
    {995, L"Georgia (SECAM D)"},
};
struct Language { const wchar_t* code; const wchar_t* name; };
static const Language languages[] = {
    {L"af", L"Afrikaans"},
    {L"am", L"Amharic"},
    {L"ar", L"Arabic"},
    {L"as", L"Assamese"},
    {L"az", L"Azerbaijani"},
    {L"ba", L"Bashkir"},
    {L"be", L"Belarusian"},
    {L"bg", L"Bulgarian"},
    {L"bn", L"Bengali"},
    {L"bo", L"Tibetan"},
    {L"br", L"Breton"},
    {L"ca", L"Catalan"},
    {L"co", L"Corsican"},
    {L"cs", L"Czech"},
    {L"cy", L"Welsh"},
    {L"da", L"Danish"},
    {L"de", L"German"},
    {L"dz", L"Dzongkha"},
    {L"el", L"Greek"},
    {L"en", L"English"},
    {L"es", L"Spanish"},
    {L"et", L"Estonian"},
    {L"eu", L"Basque"},
    {L"fa", L"Persian"},
    {L"fi", L"Finnish"},
    {L"fo", L"Faroese"},
    {L"fr", L"French"},
    {L"fy", L"Western Frisian"},
    {L"ga", L"Irish"},
    {L"gd", L"Scottish Gaelic"},
    {L"gl", L"Galician"},
    {L"gn", L"Guarani"},
    {L"gu", L"Gujarati"},
    {L"ha", L"Hausa"},
    {L"he", L"Hebrew"},
    {L"hi", L"Hindi"},
    {L"hr", L"Croatian"},
    {L"hu", L"Hungarian"},
    {L"hy", L"Armenian"},
    {L"id", L"Indonesian"},
    {L"is", L"Icelandic"},
    {L"it", L"Italian"},
    {L"iu", L"Inuktitut"},
    {L"ja", L"Japanese"},
    {L"ka", L"Georgian"},
    {L"kk", L"Kazakh"},
    {L"kl", L"Kalaallisut"},
    {L"km", L"Khmer"},
    {L"kn", L"Kannada"},
    {L"ko", L"Korean"},
    {L"ku", L"Kurdish"},
    {L"ky", L"Kyrgyz"},
    {L"la", L"Latin"},
    {L"lb", L"Luxembourgish"},
    {L"lo", L"Lao"},
    {L"lt", L"Lithuanian"},
    {L"lv", L"Latvian"},
    {L"mi", L"Maori"},
    {L"mk", L"Macedonian"},
    {L"ml", L"Malayalam"},
    {L"mn", L"Mongolian"},
    {L"mr", L"Marathi"},
    {L"ms", L"Malay"},
    {L"mt", L"Maltese"},
    {L"my", L"Burmese"},
    {L"ne", L"Nepali"},
    {L"nl", L"Dutch"},
    {L"no", L"Norwegian"},
    {L"oc", L"Occitan"},
    {L"om", L"Oromo"},
    {L"or", L"Oriya"},
    {L"pa", L"Punjabi"},
    {L"pl", L"Polish"},
    {L"ps", L"Pashto"},
    {L"pt", L"Portuguese"},
    {L"qu", L"Quechua"},
    {L"rm", L"Romansh"},
    {L"ro", L"Romanian"},
    {L"ru", L"Russian"},
    {L"rw", L"Kinyarwanda"},
    {L"sa", L"Sanskrit"},
    {L"sd", L"Sindhi"},
    {L"si", L"Sinhala"},
    {L"sk", L"Slovak"},
    {L"sl", L"Slovenian"},
    {L"so", L"Somali"},
    {L"sq", L"Albanian"},
    {L"sr", L"Serbian"},
    {L"st", L"Southern Sotho"},
    {L"sv", L"Swedish"},
    {L"sw", L"Swahili"},
    {L"ta", L"Tamil"},
    {L"te", L"Telugu"},
    {L"tg", L"Tajik"},
    {L"th", L"Thai"},
    {L"ti", L"Tigrinya"},
    {L"tk", L"Turkmen"},
    {L"tn", L"Tswana"},
    {L"tr", L"Turkish"},
    {L"ts", L"Tsonga"},
    {L"tt", L"Tatar"},
    {L"ug", L"Uyghur"},
    {L"uk", L"Ukrainian"},
    {L"ur", L"Urdu"},
    {L"uz", L"Uzbek"},
    {L"vi", L"Vietnamese"},
    {L"wo", L"Wolof"},
    {L"xh", L"Xhosa"},
    {L"yi", L"Yiddish"},
    {L"yo", L"Yoruba"},
    {L"zh", L"Chinese"},
    {L"zu", L"Zulu"},
};
void device(Catalog& c, const wchar_t* id, const wchar_t* label, const GUID& category, CString CAppSettings::*member, bool videoAudio = false) {
    Catalog::Labels labels, values;
    if (videoAudio) { labels.push_back(L"Video capture device"); values.push_back(L""); }
    CComPtr<ICreateDevEnum> system;
    CComPtr<IEnumMoniker> enumerator;
    if (SUCCEEDED(system.CoCreateInstance(CLSID_SystemDeviceEnum)) && system && system->CreateClassEnumerator(category, &enumerator, 0) == S_OK) {
        CComPtr<IMoniker> moniker;
        while (enumerator->Next(1, &moniker, nullptr) == S_OK) {
            LPOLESTR display = nullptr;
            if (SUCCEEDED(moniker->GetDisplayName(nullptr, nullptr, &display)) && display) {
                CString value(display), name(value);
                CoTaskMemFree(display);
                CComPtr<IPropertyBag> bag;
                CComVariant friendly;
                if (SUCCEEDED(moniker->BindToStorage(nullptr, nullptr, IID_PPV_ARGS(&bag))) && bag && SUCCEEDED(bag->Read(L"FriendlyName", &friendly, nullptr)) && friendly.vt == VT_BSTR && friendly.bstrVal) name = friendly.bstrVal;
                labels.push_back(name); values.push_back(value);
            }
            moniker.Release();
        }
    }
    auto addMissing = [&](const CString& value) {
        for (size_t i=0; i<values.size(); ++i) if (values[i] == value) return static_cast<int>(i);
        CString label = value.IsEmpty() ? L"None" : L"Unavailable: " + value;
        labels.push_back(label); values.push_back(value); return static_cast<int>(values.size()-1);
    };
    int current=addMissing(c.s.*member), factory=addMissing(c.defaults.*member);
    CAppSettings* s=&c.s;
    c.choice(id,label,current,factory,labels,[s,member,values](int i) { if(i<0 || i>=static_cast<int>(values.size())) return CString(L"Invalid device"); s->*member=values[i]; return CString(); });
}
void dvdLanguage(Catalog& c, const wchar_t* id, const wchar_t* name, LCID CAppSettings::*member) {
    Catalog::Labels labels{L"Default"}; std::vector<LCID> ids{0};
    for (const auto& lang: languages) { LCID v=LocaleNameToLCID(lang.code,0); if(v && v != LOCALE_CUSTOM_UNSPECIFIED) { labels.emplace_back(lang.name); ids.push_back(v); } }
    auto addMissing=[&](LCID value) { for(size_t i=0;i<ids.size();++i) if(ids[i]==value) return static_cast<int>(i); CString label; label.Format(L"Unavailable language (0x%04X)", value); labels.push_back(label); ids.push_back(value); return static_cast<int>(ids.size()-1); };
    int current=addMissing(c.s.*member), factory=addMissing(c.defaults.*member); CAppSettings* s=&c.s;
    c.choice(id,name,current,factory,labels,[s,member,ids](int i) { if(i<0 || i>=static_cast<int>(ids.size())) return CString(L"Invalid language"); s->*member=ids[i]; return CString(); });
}
CString webRootFolder(const CAppSettings* settings) {
    CString path = settings->strWebRoot;
    path.TrimLeft(L'*');
    if (PathIsRelativeW(path)) path = GetProgramDir() + path;
    return path;
}
void restartWeb(CAppSettings* s, CMainFrame* frame) { if (s->fEnableWebServer && frame) { frame->StopWebServer(); frame->StartWebServer(s->nWebServerPort); } }
}
void catalog_network(Catalog& c) {
    CAppSettings* s=&c.s; CMainFrame* frame=c.frame; const auto& d=c.defaults;
    c.group=L"Web server";
    c.toggle(L"network.web.enabled",L"Enable web server",s->fEnableWebServer,d.fEnableWebServer,[s,frame](bool v) { s->fEnableWebServer=v; if(frame) { if(v) frame->StartWebServer(s->nWebServerPort); else frame->StopWebServer(); } return CString(); });
    c.number(L"network.web.port",L"Port",s->nWebServerPort,d.nWebServerPort,APP_WEBSRVPORT_MIN,APP_WEBSRVPORT_MAX,[s,frame](int v) { s->nWebServerPort=v; restartWeb(s,frame); return CString(); });
    c.number(L"network.web.quality",L"JPEG quality",s->nWebServerQuality,d.nWebServerQuality,APP_WEBSRVQUALITY_MIN,APP_WEBSRVQUALITY_MAX,[s](int v) { s->nWebServerQuality=v; return CString(); });
    c.toggle(L"network.web.debug",L"Print debug information",s->fWebServerPrintDebugInfo,d.fWebServerPrintDebugInfo,[s](bool v) { s->fWebServerPrintDebugInfo=v; return CString(); });
    c.toggle(L"network.web.local",L"Localhost only",s->fWebServerLocalhostOnly,d.fWebServerLocalhostOnly,[s,frame](bool v) { s->fWebServerLocalhostOnly=v; restartWeb(s,frame); return CString(); });
    c.toggle(L"network.web.preview",L"Enable preview",s->bWebUIEnablePreview,d.bWebUIEnablePreview,[s](bool v) { s->bWebUIEnablePreview=v; return CString(); });
    c.toggle(L"network.web.compression",L"Use compression",s->fWebServerUseCompression,d.fWebServerUseCompression,[s](bool v) { s->fWebServerUseCompression=v; return CString(); });
    auto isRoot=[](CString v) { return v.Find(L'*')<0; };
    c.toggle(L"network.web.useroot",L"Use custom web root",isRoot(s->strWebRoot),isRoot(d.strWebRoot),[s,frame](bool v) { CString root=s->strWebRoot; root.TrimLeft(L'*'); s->strWebRoot=v ? root : CString(L"*")+root; restartWeb(s,frame); return CString(); });
    CString root=s->strWebRoot, defaultRoot=d.strWebRoot; root.TrimLeft(L'*'); defaultRoot.TrimLeft(L'*');
    c.text(L"network.web.root",L"Web root",root,defaultRoot,[s,frame](CString v) { v.TrimLeft(L'*'); s->strWebRoot=(s->strWebRoot.Find(L'*')<0 ? CString() : CString(L"*"))+v; restartWeb(s,frame); return CString(); });
    c.text(L"network.web.index",L"Default index",s->strWebDefIndex,d.strWebDefIndex,[s](CString v) { s->strWebDefIndex=v; return CString(); });
    c.text(L"network.web.cgi",L"CGI settings",s->strWebServerCGI,d.strWebServerCGI,[s,frame](CString v) { s->strWebServerCGI=v; restartWeb(s,frame); return CString(); });
    c.action(L"network.web.open",L"Open web interface",false,[s]() { if(!s->fEnableWebServer) return CString(L"Enable the web server first"); CString url; url.Format(L"http://localhost:%d/",s->nWebServerPort); if((INT_PTR)ShellExecuteW(nullptr,L"open",url,nullptr,nullptr,SW_SHOWNORMAL)<=32) return CString(L"Could not open the web interface"); return CString(); });
    c.dialog(L"network.web.browse", L"Browse for web root", false, [s,frame](HWND owner) {
        CString dir;
        auto error = settings_dialogs::pick(owner, L"Choose web root", webRootFolder(s), dir);
        if (!error.IsEmpty() || dir.IsEmpty()) return error;
        wchar_t relative[MAX_PATH]{};
        if (dir.GetLength() < MAX_PATH && PathRelativePathToW(relative, GetProgramDir(),
                FILE_ATTRIBUTE_DIRECTORY, dir, FILE_ATTRIBUTE_DIRECTORY)) dir = relative;
        if (s->strWebRoot.Find(L'*') >= 0) dir = L"*" + dir;
        if (dir != s->strWebRoot) {
            s->strWebRoot = dir;
            restartWeb(s, frame);
        }
        return CString();
    });
    c.dialog(L"network.web.deploy", L"Deploy web interface", true, [s](HWND owner) {
        CString dir;
        auto error = settings_dialogs::pick(owner, L"Choose web interface destination", webRootFolder(s), dir);
        if (error.IsEmpty() && !dir.IsEmpty()) CWebServer::Deploy(GetAddSlash(dir));
        return error;
    });
    c.group=L"Capture";
    c.choice(L"network.capture.type",L"Default capture device",s->iDefaultCaptureDevice,d.iDefaultCaptureDevice,{L"Analog",L"Digital"},[s](int v) { if(v<0 || v>1) return CString(L"Invalid capture type"); s->iDefaultCaptureDevice=v; return CString(); });
    device(c,L"network.capture.video",L"Analog video device",CLSID_VideoInputDeviceCategory,&CAppSettings::strAnalogVideo);
    device(c,L"network.capture.audio",L"Analog audio device",CLSID_AudioInputDeviceCategory,&CAppSettings::strAnalogAudio,true);
    device(c,L"network.capture.provider",L"Digital network provider",KSCATEGORY_BDA_NETWORK_PROVIDER,&CAppSettings::strBDANetworkProvider);
    device(c,L"network.capture.tuner",L"Digital tuner",KSCATEGORY_BDA_NETWORK_TUNER,&CAppSettings::strBDATuner);
    device(c,L"network.capture.receiver",L"Digital receiver",KSCATEGORY_BDA_RECEIVER_COMPONENT,&CAppSettings::strBDAReceiver);
    { Catalog::Labels labels; std::vector<int> values; for(const auto& country:countries) { CString l; l.Format(L"%d - %s",country.code,country.name); labels.push_back(l); values.push_back(country.code); }
      auto index=[&](int v) { for(size_t i=0;i<values.size();++i) if(values[i]==v) return static_cast<int>(i); CString l; l.Format(L"Unavailable country (%d)",v); labels.push_back(l); values.push_back(v); return static_cast<int>(values.size()-1); };
      int cur=index(s->iAnalogCountry), def=index(d.iAnalogCountry); c.choice(L"network.capture.country",L"Analog country",cur,def,labels,[s,values](int i) { if(i<0 || i>=static_cast<int>(values.size())) return CString(L"Invalid country"); s->iAnalogCountry=values[i]; return CString(); }); }
    c.group=L"DVD";
    c.dialog(L"network.dvd.browse", L"Browse for DVD path", false, [s](HWND owner) {
        CString dir;
        auto error = settings_dialogs::pick(owner, L"Choose DVD folder", s->strDVDPath, dir);
        if (error.IsEmpty() && !dir.IsEmpty()) s->strDVDPath = dir;
        return error;
    });
    c.toggle(L"network.dvd.maintitle",L"Start main title",s->bStartMainTitle,d.bStartMainTitle,[s](bool v) { s->bStartMainTitle=v; return CString(); });
    dvdLanguage(c,L"network.dvd.menu",L"Menu language",&CAppSettings::idMenuLang);
    dvdLanguage(c,L"network.dvd.audio",L"Audio language",&CAppSettings::idAudioLang);
    dvdLanguage(c,L"network.dvd.subtitles",L"Subtitle language",&CAppSettings::idSubtitlesLang);
    c.group=L"Online video";
    { Catalog::Labels labels; std::vector<int> values; for(auto h:g_CommonVideoHeights) { CString l; if(h) l.Format(L"%d",h); else l=L"Audio only"; labels.push_back(l); values.push_back(h); }
      auto index=[&](int v) { for(size_t i=0;i<values.size();++i) if(values[i]==v) return static_cast<int>(i); CString l; l.Format(L"%d (custom)",v); labels.push_back(l); values.push_back(v); return static_cast<int>(values.size()-1); };
      int cur=index(s->iYdlMaxHeight), def=index(d.iYdlMaxHeight); c.choice(L"network.online.height",L"Maximum video height",cur,def,labels,[s,values](int i) { if(i<0 || i>=static_cast<int>(values.size())) return CString(L"Invalid height"); s->iYdlMaxHeight=values[i]; return CString(); }); }
    { static const wchar_t* codes[]={L"en",L"ru",L"ar",L"cs",L"da",L"de",L"el",L"es",L"fi",L"fil",L"fr",L"hi",L"id",L"it",L"ja",L"ko",L"ms",L"nl",L"pl",L"pt",L"pt-BR",L"ro",L"sv",L"th",L"tr",L"uk",L"vi",L"zh"};
      Catalog::Labels labels{L"Default"}, values{L"default"};
      for(auto code:codes) { wchar_t buf[256]={}; labels.emplace_back(GetLocaleInfoEx(code,LOCALE_SLOCALIZEDDISPLAYNAME,buf,_countof(buf)) ? buf : code); values.emplace_back(code); }
      auto index=[&](const CString& v) { for(size_t i=0;i<values.size();++i) if(values[i].CompareNoCase(v)==0) return static_cast<int>(i); labels.push_back(L"Unavailable: "+v); values.push_back(v); return static_cast<int>(values.size()-1); };
      int cur=index(s->strYdlAudioLang), def=index(d.strYdlAudioLang); c.choice(L"network.online.language",L"Preferred audio language",cur,def,labels,[s,values](int i) { if(i<0 || i>=static_cast<int>(values.size())) return CString(L"Invalid language"); s->strYdlAudioLang=values[i]; return CString(); }); }
    c.dialog(L"network.online.browse", L"Browse for yt-dlp executable", false, [s](HWND owner) {
        const COMDLG_FILTERSPEC filter{L"Executable files (*.exe)", L"*.exe"};
        CString path;
        auto error = settings_dialogs::pick(owner, L"Choose yt-dlp executable",
            GetFolderPath(s->strYdlExePath), path, &filter);
        if (error.IsEmpty() && !path.IsEmpty()) s->strYdlExePath = path;
        return error;
    });
    auto address=[&](const wchar_t* id,const wchar_t* label,CStringW CAppSettings::*member) { c.text(id,label,s->*member,d.*member,[s,member](CString v) { if(!PathIsURLW(v)) return CString(L"Enter a valid URL"); s->*member=v; return CString(); }); };
    address(L"network.online.acestream",L"Ace Stream address",&CAppSettings::strAceStreamAddress);
    address(L"network.online.torrserver",L"TorrServer address",&CAppSettings::strTorrServerAddress);
    c.text(L"network.online.useragent",L"User agent",s->strUserAgent,d.strUserAgent,[s](CString v) { s->strUserAgent=v; http::userAgent=v; return CString(); });
}
