using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
[ComImport, Guid("77AA99A0-1BD6-484F-8BC7-2C654C9A9B6F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAudioSessionManager2 {
    void GetAudioSessionControl(IntPtr guid, uint flags, out IntPtr control);
    void GetSimpleAudioVolume(IntPtr guid, uint flags, out IntPtr volume);
    void GetSessionEnumerator(out IAudioSessionEnumerator sessions);
    void RegisterSessionNotification(IntPtr notification);
    void UnregisterSessionNotification(IntPtr notification);
    void RegisterDuckNotification([MarshalAs(UnmanagedType.LPWStr)] string id, IntPtr notification);
    void UnregisterDuckNotification(IntPtr notification);
}
[ComImport, Guid("E2F5BB11-0570-40CA-ACDD-3AA01277DEE8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAudioSessionEnumerator { void GetCount(out int count); void GetSession(int index, out IAudioSessionControl session); }
[ComImport, Guid("F4B1A599-7266-4319-A8CA-E70ACB11E8CD"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAudioSessionControl { }
[ComImport, Guid("BFB7FF88-7239-4FC9-8FA2-07C950BE9C6D"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAudioSessionControl2 {
    void GetState(out int state);
    void GetDisplayName(out IntPtr name);
    void SetDisplayName([MarshalAs(UnmanagedType.LPWStr)] string name, ref Guid context);
    void GetIconPath(out IntPtr path);
    void SetIconPath([MarshalAs(UnmanagedType.LPWStr)] string path, ref Guid context);
    void GetGroupingParam(out Guid group);
    void SetGroupingParam(ref Guid group, ref Guid context);
    void RegisterAudioSessionNotification(IntPtr notifications);
    void UnregisterAudioSessionNotification(IntPtr notifications);
    void GetSessionIdentifier(out IntPtr id);
    void GetSessionInstanceIdentifier(out IntPtr id);
    void GetProcessId(out uint pid);
    void IsSystemSoundsSession();
    void SetDuckingPreference(bool optOut);
}
public static class EndpointSessions {
    public static string[] ActiveForProcess(uint processId) {
        var names = new List<string>(); var enumerator = (IDeviceEnumerator)new Enumerator();
        IDeviceCollection devices = null;
        try {
            enumerator.EnumAudioEndpoints(0, 1, out devices);
            devices.GetCount(out uint count);
            for (uint i=0; i<count; ++i) {
                IDevice device = null; IPropertyStore store = null;
                IAudioSessionManager2 manager = null; IAudioSessionEnumerator sessions = null;
                try {
                    devices.Item(i, out device);
                    var iid = typeof(IAudioSessionManager2).GUID;
                    device.Activate(ref iid, 23, IntPtr.Zero, out IntPtr raw);
                    try { manager = (IAudioSessionManager2)Marshal.GetObjectForIUnknown(raw); }
                    finally { Marshal.Release(raw); }
                    manager.GetSessionEnumerator(out sessions);
                    sessions.GetCount(out int sessionCount);
                    bool found = false;
                    for (int j=0; j<sessionCount; ++j) {
                        IAudioSessionControl item = null;
                        try {
                            sessions.GetSession(j, out item);
                            var control = (IAudioSessionControl2)item;
                            control.GetProcessId(out uint pid);
                            control.GetState(out int state);
                            if (pid == processId && state == 1) found = true; // AudioSessionStateActive
                        } finally { if (item != null) Marshal.ReleaseComObject(item); }
                    }
                    if (found) {
                        device.OpenPropertyStore(0, out store);
                        var key = new PropertyKey { fmtid = new Guid("A45C254E-DF1C-4EFD-8020-67D146A850E0"), pid = 14 };
                        store.GetValue(ref key, out PropVariant value);
                        try { if (value.vt != 31 || value.ptr == IntPtr.Zero) throw new Exception("Missing endpoint name"); names.Add(Marshal.PtrToStringUni(value.ptr)); }
                        finally { PropVariantClear(ref value); }
                    }
                } finally {
                    if (sessions != null) Marshal.ReleaseComObject(sessions);
                    if (manager != null) Marshal.ReleaseComObject(manager);
                    if (store != null) Marshal.ReleaseComObject(store);
                    if (device != null) Marshal.ReleaseComObject(device);
                }
            }
        } finally { if (devices != null) Marshal.ReleaseComObject(devices); Marshal.ReleaseComObject(enumerator); }
        return names.ToArray();
    }
    [DllImport("ole32.dll")] static extern int PropVariantClear(ref PropVariant value);
}
public static class EndpointRecords {
    public static string[] Read() {
        var values = new System.Collections.Generic.List<string>();
        var enumerator = (IDeviceEnumerator)new Enumerator(); IDeviceCollection devices = null;
        try {
            enumerator.EnumAudioEndpoints(0,1,out devices); devices.GetCount(out uint count);
            for(uint i=0;i<count;i++) {
                IDevice device=null; IPropertyStore store=null;
                try {
                    devices.Item(i,out device); device.GetId(out string id); device.GetState(out uint state);
                    if(state!=1) throw new System.Exception("Endpoint no longer active");
                    device.OpenPropertyStore(0,out store);
                    var key=new PropertyKey{fmtid=new System.Guid("A45C254E-DF1C-4EFD-8020-67D146A850E0"),pid=14};
                    store.GetValue(ref key,out PropVariant value);
                    try {
                        if(value.vt!=31 || value.ptr==System.IntPtr.Zero) throw new System.Exception("Missing name");
                        values.Add(System.Runtime.InteropServices.Marshal.PtrToStringUni(value.ptr)); values.Add(id);
                    } finally { PropVariantClear(ref value); }
                } finally { if(store!=null) System.Runtime.InteropServices.Marshal.ReleaseComObject(store); if(device!=null) System.Runtime.InteropServices.Marshal.ReleaseComObject(device); }
            }
        } finally { if(devices!=null) System.Runtime.InteropServices.Marshal.ReleaseComObject(devices); System.Runtime.InteropServices.Marshal.ReleaseComObject(enumerator); }
        return values.ToArray();
    }
    [System.Runtime.InteropServices.DllImport("ole32.dll")] static extern int PropVariantClear(ref PropVariant value);
}
