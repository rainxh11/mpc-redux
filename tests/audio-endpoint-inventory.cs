using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

[ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")]
class Enumerator { }
[ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IDeviceEnumerator {
    void EnumAudioEndpoints(int flow, uint mask, out IDeviceCollection devices);
    void GetDefaultAudioEndpoint(int flow, int role, out IDevice device);
    void GetDevice([MarshalAs(UnmanagedType.LPWStr)] string id, out IDevice device);
    void RegisterEndpointNotificationCallback(IntPtr client);
    void UnregisterEndpointNotificationCallback(IntPtr client);
}
[ComImport, Guid("0BD7A1BE-7A1A-44DB-8397-CC5392387B5E"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IDeviceCollection { void GetCount(out uint count); void Item(uint index, out IDevice device); }
[ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IDevice {
    void Activate(ref Guid iid, uint clsctx, IntPtr parameters, out IntPtr obj);
    void OpenPropertyStore(uint access, out IPropertyStore store);
    void GetId([MarshalAs(UnmanagedType.LPWStr)] out string id);
    void GetState(out uint state);
}
[StructLayout(LayoutKind.Sequential)] struct PropertyKey { public Guid fmtid; public uint pid; }
[StructLayout(LayoutKind.Explicit)] struct PropVariant {
    [FieldOffset(0)] public ushort vt;
    [FieldOffset(8)] public IntPtr ptr;
    [FieldOffset(16)] public IntPtr padding;
}
[ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IPropertyStore {
    void GetCount(out uint count);
    void GetAt(uint index, out PropertyKey key);
    void GetValue(ref PropertyKey key, out PropVariant value);
    void SetValue(ref PropertyKey key, ref PropVariant value);
    void Commit();
}
public static class EndpointInventory {
    [DllImport("ole32.dll")] static extern int PropVariantClear(ref PropVariant value);
    public static string[] Read() {
        var result = new List<string>();
        var ids = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var enumerator = (IDeviceEnumerator)new Enumerator();
        IDeviceCollection devices = null;
        try {
            enumerator.EnumAudioEndpoints(0, 1, out devices); // eRender, DEVICE_STATE_ACTIVE
            devices.GetCount(out uint count);
            for (uint i = 0; i < count; i++) {
                IDevice device = null; IPropertyStore store = null;
                try {
                    devices.Item(i, out device);
                    device.GetId(out string id);
                    device.GetState(out uint state);
                    if (state != 1 || !ids.Add(id)) throw new Exception("Inactive or duplicate endpoint returned");
                    device.OpenPropertyStore(0, out store); // STGM_READ
                    var key = new PropertyKey { fmtid = new Guid("A45C254E-DF1C-4EFD-8020-67D146A850E0"), pid = 14 };
                    store.GetValue(ref key, out PropVariant value);
                    try {
                        if (value.vt != 31 || value.ptr == IntPtr.Zero) throw new Exception("Missing friendly name");
                        result.Add(Marshal.PtrToStringUni(value.ptr));
                    } finally { PropVariantClear(ref value); }
                } finally {
                    if (store != null) Marshal.ReleaseComObject(store);
                    if (device != null) Marshal.ReleaseComObject(device);
                }
            }
        } finally {
            if (devices != null) Marshal.ReleaseComObject(devices);
            Marshal.ReleaseComObject(enumerator);
        }
        return result.ToArray();
    }
}

