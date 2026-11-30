using System;
using System.Runtime.InteropServices;

// The same unowned HWND is kept for the lifetime of the worker, including while
// Windows owns a security prompt. Explorer only lists its detached presentation.
internal static class BrowserTaskbar
{
    private const int AppWindow=0x40000, ToolWindow=0x80, ExtendedStyle=-20;
    private const int Hide=0, ShowWithoutActivation=8;
    [StructLayout(LayoutKind.Sequential)]
    private struct FlashInfo {
        internal uint size;
        internal IntPtr window;
        internal uint flags, count, timeout;
    }
    [DllImport("user32.dll")] internal static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] internal static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] private static extern IntPtr SetFocus(IntPtr window);
    [DllImport("user32.dll")] private static extern bool FlashWindowEx(ref FlashInfo info);
    [DllImport("user32.dll",EntryPoint="GetWindowLongW")] private static extern int GetWindowLong(IntPtr window,int index);
    [DllImport("user32.dll",EntryPoint="SetWindowLongW")] private static extern int SetWindowLong(IntPtr window,int index,int value);
    [DllImport("user32.dll")] private static extern bool ShowWindow(IntPtr window,int command);

    internal static void ClearKeyboardFocus() { SetFocus(IntPtr.Zero); }
    internal static int Style(int current,bool listed)
    {
        return (current & ~(AppWindow | ToolWindow)) | (listed ? AppWindow : ToolWindow);
    }
    internal static bool Register(IntPtr window,bool listed)
    {
        int current=GetWindowLong(window,ExtendedStyle),next=Style(current,listed);
        if(next!=current) {
            // Explorer samples these flags as the window becomes visible. Changing
            // WinForms.ShowInTaskbar instead would recreate WebView2's parent HWND.
            ShowWindow(window,Hide);
            SetWindowLong(window,ExtendedStyle,next);
            ShowWindow(window,ShowWithoutActivation);
        }
        return (GetWindowLong(window,ExtendedStyle)&(AppWindow|ToolWindow))==(next&(AppWindow|ToolWindow));
    }
    internal static void Flash(IntPtr window)
    {
        var info = new FlashInfo { size = (uint)Marshal.SizeOf(typeof(FlashInfo)), window = window, flags = 3, count = 5 };
        FlashWindowEx(ref info);
    }
}
