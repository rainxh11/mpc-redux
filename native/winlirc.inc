// Included in mplayerc.cpp. Keep MPC-BE's command names, aliases, IDs and
// repeat rules in CWinLircClient::OnCommand and ExecuteCommand.
void CRemoteCtrlClient::Connect(CString addr)
{
    CAutoLock lock(&m_csLock);
    addr.Trim();
    if (m_nStatus != DISCONNECTED && m_addr == addr) return;

    DisConnect();
    const auto separator = addr.Find(L':');
    if (separator <= 0) return;
    CString host = addr.Left(separator).Trim();
    CString service = addr.Mid(separator + 1).Trim();
    if (host.IsEmpty() || service.IsEmpty()
            || service.SpanIncluding(L"0123456789") != service) return;
    const auto port = wcstol(service, nullptr, 10);
    if (port <= 0 || port > 65535 || !Create()) return;

    m_addr = addr;
    m_nStatus = CONNECTING;
    if (__super::Connect(host, static_cast<UINT>(port))) {
        m_nStatus = CONNECTED;
    } else if (GetLastError() != WSAEWOULDBLOCK) {
        m_nStatus = DISCONNECTED;
        Close();
    }
}

void CRemoteCtrlClient::DisConnect()
{
    CAutoLock lock(&m_csLock);
    m_nStatus = DISCONNECTED;
    m_canopyLine.Empty();
    m_canopyDiscard = false;
    if (m_hSocket != INVALID_SOCKET) {
        ShutDown(2);
        Close();
    }
}

void CRemoteCtrlClient::OnConnect(int error)
{
    CAutoLock lock(&m_csLock);
    if (error) DisConnect();
    else m_nStatus = CONNECTED;
}

void CRemoteCtrlClient::OnClose(int)
{
    DisConnect();
}

void CRemoteCtrlClient::OnReceive(int error)
{
    if (error) {
        DisConnect();
        return;
    }
    if (!m_pWnd) return;

    // FD_READ is rearmed by Receive. Keep one bounded read per callback
    // so a burst of remote keys cannot starve the playback message pump.
    char bytes[4096];
    const int count = Receive(bytes, sizeof(bytes), 0);
    if (count <= 0) {
        if (!count || GetLastError() != WSAEWOULDBLOCK) DisConnect();
        return;
    }
    for (int i = 0; i < count; ++i) {
        const char ch = bytes[i];
        if (ch == '\n') {
            CStringA line;
            if (!m_canopyDiscard) line = m_canopyLine.TrimRight('\r');
            m_canopyLine.Empty();
            m_canopyDiscard = false;
            if (!line.IsEmpty()) OnCommand(line);
        } else if (!ch || m_canopyLine.GetLength() >= 4096) {
            // Ignore the entire bad record, including any apparent command
            // after the limit. Resume parsing only at its line boundary.
            m_canopyDiscard = true;
        } else if (!m_canopyDiscard) {
            m_canopyLine += ch;
        }
    }
    __super::OnReceive(error);
}
