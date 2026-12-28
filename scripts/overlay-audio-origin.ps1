param([Parameter(Mandatory)][string]$Source, [Parameter(Mandatory)][string]$Root)
$ErrorActionPreference = 'Stop'
$relative = 'src/filters/switcher/AudioSwitcher'
$original = Join-Path $Root "MPC-BE-1.9.3/$relative"
$target = Join-Path $Source $relative
if ((Resolve-Path $original).Path -eq (Resolve-Path $target).Path) {
    throw 'Use a build copy for audio origin support.'
}
function Write-SwitcherFile([string]$name, [string]$text) {
    $path = Join-Path $target $name
    if (!(Test-Path -LiteralPath $path) -or [IO.File]::ReadAllText($path) -cne $text) {
        [IO.File]::WriteAllText($path, $text, [Text.UTF8Encoding]::new($true))
    }
}
function Replace-SwitcherAnchor([string]$text, [string]$needle, [string]$replacement) {
    if ($text.IndexOf($needle) -lt 0 -or $text.IndexOf($needle) -ne $text.LastIndexOf($needle)) {
        throw "Expected one audio switcher anchor: $needle"
    }
    $text.Replace($needle, $replacement)
}

# Preserve IAMStreamSelect for upstream callers and external switchers.
# The private extension returns a source path in the same locked traversal
# that resolved the selected pin, even for a multi-track external container.
$h = [IO.File]::ReadAllText("$original/StreamSwitcher.h")
$cpp = [IO.File]::ReadAllText("$original/StreamSwitcher.cpp")
$h = Replace-SwitcherAnchor $h '#pragma once' "#pragma once`n#include `"audio_origin.h`""
$h = Replace-SwitcherAnchor $h 'public CBaseFilter, public IAMStreamSelect' 'public CBaseFilter, public ICanopyAudioTracks'
$h = Replace-SwitcherAnchor $h 'friend class CStreamSwitcherAllocator;' @'
friend class CStreamSwitcherAllocator;
    friend class CStreamSwitcherFilter;
    CStringW canopyAudioSource;
'@
$info = 'Info(long lIndex, AM_MEDIA_TYPE** ppmt, DWORD* pdwFlags, LCID* plcid, DWORD* pdwGroup, WCHAR** ppszName, IUnknown** ppObject, IUnknown** ppUnk)'
$extended = $info.Replace('Info(', 'InfoWithSource(').Replace('ppUnk)', 'ppUnk, WCHAR** source)')
$h = Replace-SwitcherAnchor $h "STDMETHODIMP $info;" "STDMETHODIMP $info;`n    STDMETHODIMP $extended override;"
$cpp = Replace-SwitcherAnchor $cpp 'QI(IAMStreamSelect)' "QI(IAMStreamSelect)`n        QI(ICanopyAudioTracks)"
$cpp = Replace-SwitcherAnchor $cpp 'm_pSSF->CompleteConnect(PINDIR_INPUT, this, pReceivePin);' @'
canopyAudioSource.Empty();
    m_pSSF->CompleteConnect(PINDIR_INPUT, this, pReceivePin);
'@
$cpp = Replace-SwitcherAnchor $cpp 'fileName = pszName;' @'
fileName = pszName;
                if (!PathIsURLW(fileName)) canopyAudioSource = fileName;
'@
$method = "STDMETHODIMP CStreamSwitcherFilter::$info"
$cpp = Replace-SwitcherAnchor $cpp $method @"
$method
{
    return InfoWithSource(lIndex, ppmt, pdwFlags, plcid, pdwGroup, ppszName, ppObject, ppUnk, nullptr);
}

STDMETHODIMP CStreamSwitcherFilter::$extended
"@
# A pin without IAMStreamSelect normally breaks out of the outer loop
# immediately. Route it through the same source copy as a splitter stream.
$single = [regex]::Match($cpp, '(?m)^\t{4}bFound = true;\r?\n\t{4}break;')
if (!$single.Success) { throw 'Single audio stream branch not found.' }
$cpp = Replace-SwitcherAnchor $cpp $single.Value "`t`t`t`tbFound = true;"
$cpp = Replace-SwitcherAnchor $cpp 'if (bFound) {' @'
if (bFound) {
            if (source) {
                *source = nullptr;
                if (!pInputPin->canopyAudioSource.IsEmpty()) {
                    const auto hr = SHStrDupW(pInputPin->canopyAudioSource, source);
                    if (FAILED(hr)) return hr;
                }
            }
'@
# Enable pauses the graph before looking up the requested ordinal. The
# upstream implementation skipped ResumeGraph on stale ordinals and ignored
# the splitter result, leaving a different input active on a failed switch.
$selection = [regex]::Match($cpp, '(?s)if \(!pNewInputPin\) \{\s*return E_INVALIDARG;\s*\}\s*SelectInput\(pNewInputPin\);.*?ResumeGraph;\s*return S_OK;')
if (!$selection.Success) { throw 'Audio switcher selection branch not found.' }
$cpp = Replace-SwitcherAnchor $cpp $selection.Value @'
HRESULT result = E_INVALIDARG;
    if (pNewInputPin) {
        auto previous = m_pInput;
        SelectInput(pNewInputPin);
        result = S_OK;
        if (CComPtr<IAMStreamSelect> pSSF = pNewInputPin->GetStreamSelectionFilter()) {
            result = pSSF->Enable(i, dwFlags);
            if (FAILED(result) && previous != pNewInputPin) SelectInput(previous);
        }
    }

    ResumeGraph;
    return result;
'@
Write-SwitcherFile 'audio_origin.h' ([IO.File]::ReadAllText("$Root/native/audio_origin.h"))
Write-SwitcherFile 'StreamSwitcher.h' $h
Write-SwitcherFile 'StreamSwitcher.cpp' $cpp
