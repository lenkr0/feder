//! Bluetooth devices as Windows sees them: name, connection state and the
//! battery level that hands-free headsets report to Windows.
//!
//! Windows splits a Bluetooth device into several device nodes that share a
//! container ID: the main node (`BTHENUM\DEV_…` / `BTHLE\DEV_…`) carries the
//! name and the "connected" flag, the hands-free node carries the battery
//! level. This module merges them per container.
//!
//! The battery and connection keys are undocumented; see
//! `docs/research/bluetooth.md` and `docs/protocols/bluetooth.md`.
//! Bluetooth addresses (part of every instance ID) never leave this module.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::io;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use feder_core::{Error, Result};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT, CM_Get_DevNode_PropertyW,
    CM_Get_Device_ID_List_SizeW, CM_Get_Device_ID_ListW, CM_LOCATE_DEVNODE_NORMAL,
    CM_Locate_DevNodeW, CR_SUCCESS,
};
use windows_sys::Win32::Devices::DeviceQuery::{
    DEV_QUERY_RESULT_ACTION_DATA, DEVPROP_FILTER_EXPRESSION, DEVPROP_OPERATOR_EQUALS_IGNORE_CASE,
    DEVPROP_OPERATOR_OR_CLOSE, DEVPROP_OPERATOR_OR_OPEN, DevCloseObjectQuery, DevCreateObjectQuery,
    DevObjectTypeDevice, DevQueryFlagUpdateResults, DevQueryResultAdd, DevQueryResultRemove,
    DevQueryResultStateChange, DevQueryResultUpdate, DevQueryStateEnumCompleted, HDEVQUERY,
};
use windows_sys::Win32::Devices::Properties::{
    DEVPKEY_Device_ContainerId, DEVPKEY_Device_EnumeratorName, DEVPKEY_Device_FriendlyName,
    DEVPKEY_NAME, DEVPROP_STORE_SYSTEM, DEVPROP_TYPE_BOOLEAN, DEVPROP_TYPE_BYTE,
    DEVPROP_TYPE_FILETIME, DEVPROP_TYPE_GUID, DEVPROP_TYPE_STRING, DEVPROPCOMPKEY, DEVPROPERTY,
    DEVPROPTYPE,
};
use windows_sys::Win32::Foundation::DEVPROPKEY;
use windows_sys::core::GUID;

use crate::to_wide;

/// Battery level in percent, set by Windows for hands-free headsets.
const BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};
/// Time of the last battery update (FILETIME).
const BATTERY_UPDATED: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 7,
};
/// "Connected" flag on the main Bluetooth device node.
const CONNECTED: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29),
    pid: 15,
};

const ENUMERATORS: [(&str, bool); 2] = [("BTHENUM", false), ("BTHLE", true)];

/// One paired Bluetooth device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BtDevice {
    /// Anonymous, stable ID (hash of the container ID).
    pub anon_id: String,
    pub name: String,
    pub low_energy: bool,
    pub connected: bool,
    /// Last battery level Windows received (stays after disconnecting).
    pub battery: Option<u8>,
    pub battery_updated: Option<SystemTime>,
}

/// Lists all present (paired) Bluetooth devices.
pub fn enumerate() -> Result<Vec<BtDevice>> {
    let mut by_container: BTreeMap<String, BtDevice> = BTreeMap::new();
    for (enumerator, low_energy) in ENUMERATORS {
        let main_prefix = format!("{enumerator}\\DEV_");
        for instance in device_ids(enumerator)? {
            let Some(node) = locate(&instance) else {
                continue;
            };
            let Some(container) = prop_guid(node, &DEVPKEY_Device_ContainerId) else {
                continue;
            };
            let entry = by_container
                .entry(container.clone())
                .or_insert_with(|| BtDevice {
                    anon_id: format!("{:016x}", crate::hid::fnv1a(container.as_bytes())),
                    name: String::new(),
                    low_energy,
                    connected: false,
                    battery: None,
                    battery_updated: None,
                });
            // Dual-mode devices (e.g. MOMENTUM 4) have a Classic and an LE main
            // node; usually only one of them is connected. Classic nodes are
            // enumerated first, so `low_energy` stays false for such devices.
            if instance.to_uppercase().starts_with(&main_prefix) {
                if entry.name.is_empty() {
                    entry.name = prop_string(node, &DEVPKEY_Device_FriendlyName)
                        .or_else(|| prop_string(node, &DEVPKEY_NAME))
                        .unwrap_or_default();
                }
                entry.connected |= prop_bool(node, &CONNECTED).unwrap_or(false);
            }
            if let Some(level) = prop_byte(node, &BATTERY) {
                let updated = prop_filetime(node, &BATTERY_UPDATED);
                if entry.battery.is_none() || updated > entry.battery_updated {
                    entry.battery = Some(level.min(100));
                    entry.battery_updated = updated;
                }
            }
        }
    }
    Ok(by_container
        .into_values()
        .filter(|d| !d.name.is_empty())
        .collect())
}

fn device_ids(enumerator: &str) -> Result<Vec<String>> {
    let filter = to_wide(enumerator);
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    for _ in 0..3 {
        let mut len = 0u32;
        // SAFETY: `len` receives the required size in characters.
        let rc = unsafe { CM_Get_Device_ID_List_SizeW(&mut len, filter.as_ptr(), flags) };
        if rc != CR_SUCCESS {
            // No Bluetooth enumerator (no adapter): no devices.
            return Ok(Vec::new());
        }
        let mut buf = vec![0u16; len as usize];
        // SAFETY: `buf` holds `len` characters.
        let rc = unsafe { CM_Get_Device_ID_ListW(filter.as_ptr(), buf.as_mut_ptr(), len, flags) };
        if rc == CR_SUCCESS {
            return Ok(buf
                .split(|&c| c == 0)
                .filter(|s| !s.is_empty())
                .map(String::from_utf16_lossy)
                .collect());
        }
    }
    Err(Error::Io(io::Error::other(
        "the Bluetooth device list kept changing",
    )))
}

fn locate(instance: &str) -> Option<u32> {
    let wide = to_wide(instance);
    let mut node = 0u32;
    // SAFETY: `wide` is NUL-terminated; only present devices are found.
    let rc = unsafe { CM_Locate_DevNodeW(&mut node, wide.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) };
    (rc == CR_SUCCESS).then_some(node)
}

/// Reads a property into `buf`; returns its type and size on success.
fn prop_raw(node: u32, key: &DEVPROPKEY, buf: &mut [u8]) -> Option<(DEVPROPTYPE, usize)> {
    let mut kind: DEVPROPTYPE = 0;
    let mut size = buf.len() as u32;
    // SAFETY: `buf` holds `size` bytes.
    let rc =
        unsafe { CM_Get_DevNode_PropertyW(node, key, &mut kind, buf.as_mut_ptr(), &mut size, 0) };
    (rc == CR_SUCCESS).then_some((kind, size as usize))
}

fn prop_byte(node: u32, key: &DEVPROPKEY) -> Option<u8> {
    let mut buf = [0u8; 1];
    match prop_raw(node, key, &mut buf)? {
        (DEVPROP_TYPE_BYTE, 1) => Some(buf[0]),
        _ => None,
    }
}

fn prop_bool(node: u32, key: &DEVPROPKEY) -> Option<bool> {
    let mut buf = [0u8; 1];
    match prop_raw(node, key, &mut buf)? {
        (DEVPROP_TYPE_BOOLEAN, 1) => Some(buf[0] != 0),
        _ => None,
    }
}

fn prop_filetime(node: u32, key: &DEVPROPKEY) -> Option<SystemTime> {
    let mut buf = [0u8; 8];
    match prop_raw(node, key, &mut buf)? {
        (DEVPROP_TYPE_FILETIME, 8) => {
            // FILETIME: 100 ns intervals since 1601-01-01.
            let ticks = u64::from_le_bytes(buf);
            let unix_ticks = ticks.checked_sub(116_444_736_000_000_000)?;
            Some(UNIX_EPOCH + Duration::from_nanos(unix_ticks * 100))
        }
        _ => None,
    }
}

fn prop_guid(node: u32, key: &DEVPROPKEY) -> Option<String> {
    let mut buf = [0u8; 16];
    match prop_raw(node, key, &mut buf)? {
        (DEVPROP_TYPE_GUID, 16) => Some(buf.iter().map(|b| format!("{b:02x}")).collect()),
        _ => None,
    }
}

fn prop_string(node: u32, key: &DEVPROPKEY) -> Option<String> {
    let mut buf = [0u8; 512];
    match prop_raw(node, key, &mut buf)? {
        (DEVPROP_TYPE_STRING, n) => {
            let wide: Vec<u16> = buf[..n]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .take_while(|&c| c != 0)
                .collect();
            Some(String::from_utf16_lossy(&wide).trim().to_owned()).filter(|s| !s.is_empty())
        }
        _ => None,
    }
}

struct WatchContext {
    ready: AtomicBool,
    callback: Box<dyn Fn() + Send + Sync>,
}

/// Calls a function whenever a Bluetooth device is added, removed, connects,
/// disconnects or reports a new battery level. Uses a Windows device query
/// with update notifications: no polling. Stops when dropped.
pub struct BtWatcher {
    query: HDEVQUERY,
    context: *mut WatchContext,
}

impl std::fmt::Debug for BtWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BtWatcher").finish_non_exhaustive()
    }
}

// SAFETY: the query handle may be closed from any thread; the callback is
// `Send + Sync`.
unsafe impl Send for BtWatcher {}

impl BtWatcher {
    pub fn new(callback: impl Fn() + Send + Sync + 'static) -> io::Result<Self> {
        let requested = [CONNECTED, BATTERY].map(|key| DEVPROPCOMPKEY {
            Key: key,
            Store: DEVPROP_STORE_SYSTEM,
            LocaleName: ptr::null(),
        });
        let names: Vec<Vec<u16>> = ENUMERATORS.iter().map(|(e, _)| to_wide(e)).collect();
        let enumerator_is = |name: &Vec<u16>| DEVPROP_FILTER_EXPRESSION {
            Operator: DEVPROP_OPERATOR_EQUALS_IGNORE_CASE,
            Property: DEVPROPERTY {
                CompKey: DEVPROPCOMPKEY {
                    Key: DEVPKEY_Device_EnumeratorName,
                    Store: DEVPROP_STORE_SYSTEM,
                    LocaleName: ptr::null(),
                },
                Type: DEVPROP_TYPE_STRING,
                BufferSize: (name.len() * 2) as u32,
                Buffer: name.as_ptr().cast_mut().cast::<c_void>(),
            },
        };
        // SAFETY: an operator-only expression is all zeros apart from the operator.
        let mut open: DEVPROP_FILTER_EXPRESSION = unsafe { std::mem::zeroed() };
        open.Operator = DEVPROP_OPERATOR_OR_OPEN;
        // SAFETY: as above.
        let mut close: DEVPROP_FILTER_EXPRESSION = unsafe { std::mem::zeroed() };
        close.Operator = DEVPROP_OPERATOR_OR_CLOSE;
        let filter = [
            open,
            enumerator_is(&names[0]),
            enumerator_is(&names[1]),
            close,
        ];

        let context = Box::into_raw(Box::new(WatchContext {
            ready: AtomicBool::new(false),
            callback: Box::new(callback),
        }));
        let mut query: HDEVQUERY = ptr::null_mut();
        // SAFETY: all arrays live until the call returns (Windows copies them);
        // `context` stays alive until the query is closed in Drop.
        let hr = unsafe {
            DevCreateObjectQuery(
                DevObjectTypeDevice,
                DevQueryFlagUpdateResults as u32,
                requested.len() as u32,
                requested.as_ptr(),
                filter.len() as u32,
                filter.as_ptr(),
                Some(on_result),
                context.cast_const().cast::<c_void>(),
                &mut query,
            )
        };
        if hr < 0 {
            // SAFETY: the query was not created, so Windows never used `context`.
            drop(unsafe { Box::from_raw(context) });
            return Err(io::Error::other(format!(
                "DevCreateObjectQuery failed (0x{hr:08X})"
            )));
        }
        Ok(BtWatcher { query, context })
    }
}

impl Drop for BtWatcher {
    fn drop(&mut self) {
        // SAFETY: without DevQueryFlagAsyncClose, closing waits for running
        // callbacks; afterwards nobody uses `context` any more.
        unsafe {
            DevCloseObjectQuery(self.query);
            drop(Box::from_raw(self.context));
        }
    }
}

unsafe extern "system" fn on_result(
    _query: HDEVQUERY,
    context: *const c_void,
    data: *const DEV_QUERY_RESULT_ACTION_DATA,
) {
    // SAFETY: `context` is the WatchContext registered in BtWatcher::new and
    // `data` is valid for the duration of the callback.
    let (context, data) = unsafe { (&*context.cast::<WatchContext>(), &*data) };
    let action = data.Action;
    if action == DevQueryResultStateChange {
        // SAFETY: for state changes the union holds the state.
        if unsafe { data.Data.State } == DevQueryStateEnumCompleted {
            context.ready.store(true, Ordering::Release);
        }
    } else if [DevQueryResultAdd, DevQueryResultUpdate, DevQueryResultRemove].contains(&action)
        // Ignore the initial enumeration; report real changes only.
        && context.ready.load(Ordering::Acquire)
    {
        (context.callback)();
    }
}
