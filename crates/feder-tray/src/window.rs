//! The hidden window that receives tray callbacks and system broadcasts, and
//! the message loop. It is a normal (never shown) top-level window, not a
//! message-only window: only top-level windows receive broadcasts such as
//! `TaskbarCreated` and `WM_SETTINGCHANGE`.

use std::mem;
use std::ptr;

use feder_win::to_wide;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetDpiForWindow,
    GetSystemMetricsForDpi, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DispatchMessageW, FindWindowW, GetMessageW, KillTimer, MSG, RegisterClassExW,
    RegisterWindowMessageW, SM_CXSMICON, SetCoalescableTimer, TranslateMessage, WNDCLASSEXW,
    WNDPROC, WS_OVERLAPPED,
};

/// Makes the process per-monitor DPI aware, so icon sizes are exact and not
/// blurred by Windows scaling.
pub fn enable_per_monitor_dpi() {
    // SAFETY: no pointers involved; failure only means the default awareness stays.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// Creates the hidden window. Returns `None` on failure.
pub fn create_hidden(class_name: &str, wndproc: WNDPROC) -> Option<HWND> {
    let class_name = to_wide(class_name);
    let title = to_wide("Feder");
    // SAFETY: a null module name returns the handle of the current exe.
    let instance = unsafe { GetModuleHandleW(ptr::null()) };
    // SAFETY: WNDCLASSEXW is a plain C struct; zero is valid for unused fields.
    let mut class: WNDCLASSEXW = unsafe { mem::zeroed() };
    class.cbSize = size_of::<WNDCLASSEXW>() as u32;
    class.lpfnWndProc = wndproc;
    class.hInstance = instance;
    class.lpszClassName = class_name.as_ptr();
    // SAFETY: `class` is valid and its strings outlive the call.
    if unsafe { RegisterClassExW(&class) } == 0 {
        log::error!("RegisterClassExW failed");
        return None;
    }
    // SAFETY: the class was registered above; the window is never shown.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        )
    };
    (!hwnd.is_null()).then_some(hwnd)
}

/// Runs the message loop until `WM_QUIT` and returns its exit code.
pub fn run_message_loop() -> i32 {
    // SAFETY: MSG is a plain C struct.
    let mut msg: MSG = unsafe { mem::zeroed() };
    loop {
        // SAFETY: `msg` is valid; a null HWND receives messages for all windows of this thread.
        let result = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
        if result <= 0 {
            return if result == 0 { msg.wParam as i32 } else { 1 };
        }
        // SAFETY: `msg` was filled by GetMessageW.
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Registers (or looks up) a system-wide window message.
pub fn register_message(name: &str) -> u32 {
    let name = to_wide(name);
    // SAFETY: `name` is NUL-terminated.
    unsafe { RegisterWindowMessageW(name.as_ptr()) }
}

/// Starts or restarts a timer. Windows may delay it slightly to bundle
/// wake-ups with other timers, which saves power.
pub fn set_timer(hwnd: HWND, id: usize, millis: u32) {
    // SAFETY: `hwnd` is our window; no callback, so WM_TIMER is posted.
    unsafe { SetCoalescableTimer(hwnd, id, millis, None, 0) };
}

pub fn kill_timer(hwnd: HWND, id: usize) {
    // SAFETY: killing a timer that does not exist is harmless.
    unsafe { KillTimer(hwnd, id) };
}

/// Pixel size of small icons on the monitor that shows the taskbar.
pub fn tray_icon_size() -> u32 {
    let taskbar = to_wide("Shell_TrayWnd");
    // SAFETY: plain lookups; a missing taskbar falls back to the system DPI.
    unsafe {
        let hwnd = FindWindowW(taskbar.as_ptr(), ptr::null());
        let mut dpi = if hwnd.is_null() {
            0
        } else {
            GetDpiForWindow(hwnd)
        };
        if dpi == 0 {
            dpi = GetDpiForSystem();
        }
        let size = GetSystemMetricsForDpi(SM_CXSMICON, dpi);
        u32::try_from(size).ok().filter(|&s| s >= 16).unwrap_or(16)
    }
}
