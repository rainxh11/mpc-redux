#pragma once

// Private extension of the statically linked audio switcher. Stream names
// can be language tags or pin labels. The extra string is the original
// source filename for this ordinal and uses the COM task allocator.
interface __declspec(uuid("47b2550e-0d9a-4fba-adfd-06dbbcf4b880"))
ICanopyAudioTracks : public IAMStreamSelect {
    STDMETHOD(InfoWithSource)(long, AM_MEDIA_TYPE**, DWORD*, LCID*, DWORD*, WCHAR**,
                              IUnknown**, IUnknown**, WCHAR** source) PURE;
};
