//! Notifications when HID devices are plugged in or removed.
//!
//! Uses `CM_Register_Notification`: no window and no polling. The callback
//! runs on a Windows thread-pool thread and should only hand the event over
//! (e.g. `PostMessage` to the tray window).

use std::ffi::c_void;
use std::io;
use std::ptr;

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL,
    CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL, CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER,
    CM_NOTIFY_FILTER_0, CM_NOTIFY_FILTER_0_0, CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
    CM_Register_Notification, CM_Unregister_Notification, CR_SUCCESS, HCMNOTIFICATION,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::HidD_GetHidGuid;
use windows_sys::core::GUID;

/// What changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HidChange {
    Arrived,
    Removed,
}

type Callback = Box<dyn Fn(HidChange) + Send + Sync>;

/// Calls a function whenever a HID interface appears or disappears.
/// Unregisters when dropped.
#[derive(Debug)]
pub struct HidWatcher {
    handle: HCMNOTIFICATION,
    context: *mut Callback,
}

// SAFETY: the notification handle may be unregistered from any thread, and the
// callback itself is `Send + Sync`.
unsafe impl Send for HidWatcher {}

impl HidWatcher {
    pub fn new(callback: impl Fn(HidChange) + Send + Sync + 'static) -> io::Result<Self> {
        let mut guid = GUID::from_u128(0);
        // SAFETY: writes the HID class GUID.
        unsafe { HidD_GetHidGuid(&mut guid) };
        let filter = CM_NOTIFY_FILTER {
            cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
            Flags: 0,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
            Reserved: 0,
            u: CM_NOTIFY_FILTER_0 {
                DeviceInterface: CM_NOTIFY_FILTER_0_0 { ClassGuid: guid },
            },
        };
        let context: *mut Callback = Box::into_raw(Box::new(Box::new(callback)));
        let mut handle: HCMNOTIFICATION = ptr::null_mut();
        // SAFETY: `filter` is valid for the call; `context` stays alive until
        // the notification is unregistered in Drop.
        let rc = unsafe {
            CM_Register_Notification(
                &filter,
                context.cast_const().cast::<c_void>(),
                Some(on_notify),
                &mut handle,
            )
        };
        if rc != CR_SUCCESS {
            // SAFETY: registration failed, so Windows never saw `context`.
            drop(unsafe { Box::from_raw(context) });
            return Err(io::Error::other(format!(
                "CM_Register_Notification failed ({rc})"
            )));
        }
        Ok(HidWatcher { handle, context })
    }
}

impl Drop for HidWatcher {
    fn drop(&mut self) {
        // SAFETY: unregistering waits for running callbacks to finish, after
        // which nobody uses `context` any more.
        unsafe {
            CM_Unregister_Notification(self.handle);
            drop(Box::from_raw(self.context));
        }
    }
}

unsafe extern "system" fn on_notify(
    _handle: HCMNOTIFICATION,
    context: *const c_void,
    action: CM_NOTIFY_ACTION,
    _data: *const CM_NOTIFY_EVENT_DATA,
    _size: u32,
) -> u32 {
    // SAFETY: `context` is the `Callback` registered in `HidWatcher::new`,
    // alive until the watcher is dropped.
    let callback = unsafe { &*context.cast::<Callback>() };
    match action {
        CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL => callback(HidChange::Arrived),
        CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL => callback(HidChange::Removed),
        _ => {}
    }
    0
}
