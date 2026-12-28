param([Parameter(Mandatory)][string]$Bar)
# VobSub exposes a single ISubStream object with multiple languages. Each has
# its own cue list and packet indices, even when the provider and FPS match.
$Bar = $Bar.Replace('if (m_pSubStream != pSubStream || m_fps != fps) {', @'
const int stream = pSubStream ? pSubStream->GetStream() : -1;
	if (m_pSubStream != pSubStream || m_fps != fps || canopyStream != stream) {
		canopyStream = stream;
'@)
$Bar = $Bar -replace '(void CPlayerSubresyncBar::(?:ResetSubtitle|UpdatePreview)\(\)\s*\{)', '$1 ++canopyRevision;'
$Bar = $Bar.Replace('m_sts.Empty();','m_sts.Empty(); m_subtimes.clear();')
$Bar = $Bar -replace '(bool CPlayerSubresyncBar::ShiftSubtitle\([^\r\n]*\)\s*\{)', '$1 if (nItem < 0 || size_t(nItem) >= m_sts.GetCount()) return false;'
$Bar = $Bar -replace '(?s)(else if \(id == STYLEEDIT\) \{).*?(\} else if \(id == LAYERDEC)', '$1 extern BOOL canopy_queue(UINT); canopy_queue(ID_SUBTITLES_STYLES); $2'
if (!$Bar.Contains('canopyStream = stream;')) { throw 'Missing resync provider selection hook' }
return $Bar
