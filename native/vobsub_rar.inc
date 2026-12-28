// This bridge is synchronous. Never let an MFC exception cross the Rust ABI.
extern "C" int canopy_vobsub_rar(const wchar_t*, size_t,
	int (*)(void*, const unsigned char*, size_t), void*);

static int canopy_vobsub_write(void* context, const unsigned char* data, size_t size)
{
	if (!context || !data || size > UINT_MAX) {
		return 0;
	}
	try {
		static_cast<CMemFile*>(context)->Write(data, static_cast<UINT>(size));
		return 1;
	} catch (CException* e) {
		e->Delete();
	} catch (...) {
	}
	return 0;
}

bool CVobSubFile::ReadRar(CString fn)
{
	try {
		m_sub.SetLength(0);
		m_sub.SeekToBegin();
		if (canopy_vobsub_rar(fn.GetString(), static_cast<size_t>(fn.GetLength()),
				canopy_vobsub_write, &m_sub)) {
			m_sub.SeekToBegin();
			return true;
		}
		m_sub.SetLength(0);
		m_sub.SeekToBegin();
	} catch (CException* e) {
		e->Delete();
	} catch (...) {
	}
	return false;
}
