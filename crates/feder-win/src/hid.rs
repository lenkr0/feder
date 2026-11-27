//! HID access: finding devices, grouping their top-level collections per USB
//! interface, overlapped I/O and feature reports.
//!
//! Windows exposes every HID top-level collection as its own device path.
//! Feder groups the collections of one USB interface (same parent device
//! node) into one [`HidDevice`], so a protocol sees e.g. the short and the
//! long HID++ collection of a receiver as one transport.
//!
//! Device paths and instance IDs can contain serial numbers or Bluetooth
//! addresses. They stay inside this module and are never logged or recorded.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::io;
use std::ptr;
use std::time::Duration;

use feder_core::transport::{Collection, HidCandidate, HidInfo, HidProvider, HidTransport};
use feder_core::{Error, Result};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_IDW, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_PropertyW, CM_Get_Parent,
    CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CR_SUCCESS,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData, HidD_GetAttributes,
    HidD_GetFeature, HidD_GetHidGuid, HidD_GetPreparsedData, HidD_GetProductString,
    HidD_SetFeature, HidP_GetCaps,
};
use windows_sys::Win32::Devices::Properties::{DEVPKEY_Device_InstanceId, DEVPROPTYPE};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
    WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForMultipleObjects};
use windows_sys::core::GUID;

use crate::to_wide;

/// How long a write may take before it is cancelled.
const WRITE_TIMEOUT_MS: u32 = 1000;

/// One USB interface (or Bluetooth device) with its HID collections.
#[derive(Clone, Debug)]
pub struct HidDevice {
    pub info: HidInfo,
    /// Anonymous, stable ID of this interface on this machine (hash of the
    /// parent device instance ID). Safe to log; reveals no serial number.
    pub anon_id: String,
    paths: Vec<(String, Collection)>,
}

pub use feder_core::transport::OpenMode;

impl HidDevice {
    /// Opens the collections selected by `filter`.
    ///
    /// In [`OpenMode::ReadWrite`], collections that cannot be opened for I/O
    /// (Windows owns mouse/keyboard collections) are opened feature-only.
    pub fn open(&self, mode: OpenMode, filter: impl Fn(&Collection) -> bool) -> Result<WinHid> {
        let mut cols = Vec::new();
        for (path, caps) in self.paths.iter().filter(|(_, c)| filter(c)) {
            let handle = match mode {
                OpenMode::ReadWrite => open_path(path, GENERIC_READ | GENERIC_WRITE)
                    .map(|h| (h, true))
                    .or_else(|_| open_path(path, 0).map(|h| (h, false))),
                OpenMode::FeatureOnly => open_path(path, 0).map(|h| (h, false)),
            };
            match handle {
                Ok((handle, io)) => cols.push(Col {
                    handle,
                    caps: *caps,
                    io,
                    read: None,
                }),
                Err(e) => log::debug!("cannot open a collection of {}: {e}", self.info.describe()),
            }
        }
        if cols.is_empty() {
            return Err(Error::Io(io::Error::other(format!(
                "no collection of {} could be opened",
                self.info.describe()
            ))));
        }
        let mut info = self.info.clone();
        info.collections = cols.iter().map(|c| c.caps).collect();
        Ok(WinHid { info, cols })
    }
}

/// [`HidProvider`] backed by Windows.
#[derive(Debug, Default)]
pub struct WinHidProvider;

impl HidProvider for WinHidProvider {
    fn list(&self) -> Result<Vec<HidCandidate>> {
        Ok(enumerate()?
            .into_iter()
            .map(|d| HidCandidate {
                key: d.anon_id,
                info: d.info,
            })
            .collect())
    }

    fn open(
        &self,
        key: &str,
        mode: OpenMode,
        filter: &dyn Fn(&Collection) -> bool,
    ) -> Result<Box<dyn HidTransport>> {
        let device = enumerate()?
            .into_iter()
            .find(|d| d.anon_id == key)
            .ok_or_else(|| Error::Io(io::Error::other("HID interface disappeared")))?;
        Ok(Box::new(device.open(mode, filter)?))
    }
}

/// Lists all present HID devices, grouped per USB interface and sorted by
/// VID, PID and interface.
pub fn enumerate() -> Result<Vec<HidDevice>> {
    let mut guid = GUID::from_u128(0);
    // SAFETY: writes the HID class GUID into `guid`.
    unsafe { HidD_GetHidGuid(&mut guid) };

    let mut groups: BTreeMap<String, HidDevice> = BTreeMap::new();
    for path in interface_paths(&guid)? {
        let Some((attrs, caps, product)) = query(&path) else {
            continue;
        };
        let instance = interface_instance_id(&path).unwrap_or_default();
        let parent = parent_instance_id(&instance).unwrap_or_else(|| instance.clone());
        let collection = Collection {
            usage_page: caps.UsagePage,
            usage: caps.Usage,
            input_len: caps.InputReportByteLength,
            output_len: caps.OutputReportByteLength,
            feature_len: caps.FeatureReportByteLength,
        };
        let entry = groups.entry(parent.clone()).or_insert_with(|| HidDevice {
            info: HidInfo {
                vid: attrs.VendorID,
                pid: attrs.ProductID,
                version: attrs.VersionNumber,
                interface: interface_number(&instance),
                product: product.clone(),
                collections: Vec::new(),
            },
            anon_id: format!("{:016x}", fnv1a(parent.to_uppercase().as_bytes())),
            paths: Vec::new(),
        });
        if entry.info.product.is_none() {
            entry.info.product = product;
        }
        entry.info.collections.push(collection);
        entry.paths.push((path, collection));
    }

    let mut devices: Vec<HidDevice> = groups.into_values().collect();
    for d in &mut devices {
        d.paths.sort_by_key(|(_, c)| (c.usage_page, c.usage));
        d.info.collections = d.paths.iter().map(|(_, c)| *c).collect();
    }
    devices.sort_by_key(|d| (d.info.vid, d.info.pid, d.info.interface, d.anon_id.clone()));
    Ok(devices)
}

fn interface_paths(guid: &GUID) -> Result<Vec<String>> {
    for _ in 0..3 {
        let mut len: u32 = 0;
        // SAFETY: `len` receives the required buffer size in characters.
        let rc = unsafe {
            CM_Get_Device_Interface_List_SizeW(
                &mut len,
                guid,
                ptr::null(),
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        if rc != CR_SUCCESS {
            return Err(Error::Io(io::Error::other(format!(
                "CM_Get_Device_Interface_List_SizeW failed ({rc})"
            ))));
        }
        let mut buf = vec![0u16; len as usize];
        // SAFETY: `buf` holds `len` UTF-16 units.
        let rc = unsafe {
            CM_Get_Device_Interface_ListW(
                guid,
                ptr::null(),
                buf.as_mut_ptr(),
                len,
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        if rc == CR_SUCCESS {
            return Ok(buf
                .split(|&c| c == 0)
                .filter(|s| !s.is_empty())
                .map(String::from_utf16_lossy)
                .collect());
        }
        // The list changed between the two calls (device plugged in); retry.
    }
    Err(Error::Io(io::Error::other(
        "the HID device list kept changing",
    )))
}

fn open_path(path: &str, access: u32) -> io::Result<HANDLE> {
    let wide = to_wide(path);
    // SAFETY: `wide` is NUL-terminated; no security attributes or template.
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        Err(io::Error::last_os_error())
    } else {
        Ok(handle)
    }
}

/// Reads attributes, capabilities and product string with a zero-access handle.
fn query(path: &str) -> Option<(HIDD_ATTRIBUTES, HIDP_CAPS, Option<String>)> {
    let handle = open_path(path, 0).ok()?;
    let guard = HandleGuard(handle);
    // SAFETY: HIDD_ATTRIBUTES is a plain C struct.
    let mut attrs: HIDD_ATTRIBUTES = unsafe { std::mem::zeroed() };
    attrs.Size = size_of::<HIDD_ATTRIBUTES>() as u32;
    // SAFETY: `attrs` is valid and sized.
    if !unsafe { HidD_GetAttributes(guard.0, &mut attrs) } {
        return None;
    }
    let mut preparsed = 0isize;
    // SAFETY: `preparsed` receives a buffer that is freed below.
    if !unsafe { HidD_GetPreparsedData(guard.0, &mut preparsed) } {
        return None;
    }
    // SAFETY: HIDP_CAPS is a plain C struct.
    let mut caps: HIDP_CAPS = unsafe { std::mem::zeroed() };
    // SAFETY: `preparsed` is valid until freed below; `caps` is writable.
    let status = unsafe { HidP_GetCaps(preparsed, &mut caps) };
    // SAFETY: frees the buffer from HidD_GetPreparsedData exactly once.
    unsafe { HidD_FreePreparsedData(preparsed) };
    if status != HIDP_STATUS_SUCCESS {
        return None;
    }
    let mut name = [0u16; 128];
    // SAFETY: `name` holds 256 bytes.
    let product =
        unsafe { HidD_GetProductString(guard.0, name.as_mut_ptr().cast::<c_void>(), 256) }
            .then(|| {
                let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
                String::from_utf16_lossy(&name[..len]).trim().to_owned()
            })
            .filter(|s| !s.is_empty());
    Some((attrs, caps, product))
}

fn interface_instance_id(path: &str) -> Option<String> {
    let wide = to_wide(path);
    let mut buf = [0u16; 512];
    let mut size = (buf.len() * 2) as u32;
    let mut kind: DEVPROPTYPE = 0;
    // SAFETY: `buf` holds `size` bytes; the property is a string.
    let rc = unsafe {
        CM_Get_Device_Interface_PropertyW(
            wide.as_ptr(),
            &DEVPKEY_Device_InstanceId,
            &mut kind,
            buf.as_mut_ptr().cast::<u8>(),
            &mut size,
            0,
        )
    };
    (rc == CR_SUCCESS).then(|| wide_to_string(&buf))
}

fn parent_instance_id(instance: &str) -> Option<String> {
    let wide = to_wide(instance);
    let mut node = 0u32;
    let mut parent = 0u32;
    let mut buf = [0u16; 512];
    // SAFETY: plain configuration-manager lookups with valid buffers.
    unsafe {
        if CM_Locate_DevNodeW(&mut node, wide.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS
            || CM_Get_Parent(&mut parent, node, 0) != CR_SUCCESS
            || CM_Get_Device_IDW(parent, buf.as_mut_ptr(), buf.len() as u32, 0) != CR_SUCCESS
        {
            return None;
        }
    }
    Some(wide_to_string(&buf))
}

fn wide_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// Extracts the USB interface number from an instance ID (`…&MI_02&…`).
fn interface_number(instance: &str) -> Option<u8> {
    let upper = instance.to_uppercase();
    let pos = upper.find("&MI_")?;
    u8::from_str_radix(upper.get(pos + 4..pos + 6)?, 16).ok()
}

/// FNV-1a, 64 bit: a stable, non-cryptographic hash for anonymous IDs.
pub(crate) fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

struct HandleGuard(HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        // SAFETY: the guard owns the handle.
        unsafe { CloseHandle(self.0) };
    }
}

/// An open [`HidDevice`].
#[derive(Debug)]
pub struct WinHid {
    info: HidInfo,
    cols: Vec<Col>,
}

// SAFETY: the handles and OVERLAPPED buffers are owned exclusively by this
// value; Win32 file handles may be used from any thread.
unsafe impl Send for WinHid {}

#[derive(Debug)]
struct Col {
    handle: HANDLE,
    caps: Collection,
    /// `false` for feature-only handles.
    io: bool,
    read: Option<Box<PendingRead>>,
}

/// A read that may still be in flight. Boxed so the OVERLAPPED structure and
/// the buffer keep their addresses while Windows writes into them.
struct PendingRead {
    ov: OVERLAPPED,
    buf: Vec<u8>,
    state: ReadState,
}

impl std::fmt::Debug for PendingRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingRead")
            .field("len", &self.buf.len())
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReadState {
    Idle,
    Pending,
    Ready(u32),
}

impl Col {
    /// Makes sure a read is in flight (or a completed one is waiting).
    fn arm(&mut self) -> Result<()> {
        if !self.io || self.caps.input_len == 0 {
            return Ok(());
        }
        if self.read.is_none() {
            // SAFETY: manual-reset event, initially not signaled.
            let event = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
            if event.is_null() {
                return Err(Error::Io(io::Error::last_os_error()));
            }
            // SAFETY: OVERLAPPED is a plain C struct.
            let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
            ov.hEvent = event;
            self.read = Some(Box::new(PendingRead {
                ov,
                buf: vec![0; usize::from(self.caps.input_len)],
                state: ReadState::Idle,
            }));
        }
        let read = self.read.as_mut().expect("just created");
        if read.state != ReadState::Idle {
            return Ok(());
        }
        let mut done = 0u32;
        // SAFETY: the buffer and OVERLAPPED live in a Box that outlives the I/O
        // (Drop cancels and waits for pending reads).
        let ok = unsafe {
            ReadFile(
                self.handle,
                read.buf.as_mut_ptr(),
                read.buf.len() as u32,
                &mut done,
                &mut read.ov,
            )
        } != 0;
        if ok {
            read.state = ReadState::Ready(done);
            return Ok(());
        }
        // SAFETY: called right after ReadFile on this thread.
        match unsafe { GetLastError() } {
            ERROR_IO_PENDING => {
                read.state = ReadState::Pending;
                Ok(())
            }
            code => Err(Error::Io(io::Error::from_raw_os_error(code as i32))),
        }
    }

    /// Collects the result of a signaled read.
    fn complete(&mut self) -> Result<()> {
        let Some(read) = self.read.as_mut() else {
            return Ok(());
        };
        let mut done = 0u32;
        // SAFETY: the read was started on this handle with this OVERLAPPED.
        let ok = unsafe { GetOverlappedResult(self.handle, &read.ov, &mut done, 0) } != 0;
        if ok {
            read.state = ReadState::Ready(done);
            Ok(())
        } else {
            read.state = ReadState::Idle;
            Err(Error::Io(io::Error::last_os_error()))
        }
    }
}

impl WinHid {
    fn take_ready(&mut self, buf: &mut [u8]) -> Option<usize> {
        for col in &mut self.cols {
            if let Some(read) = col.read.as_mut()
                && let ReadState::Ready(n) = read.state
            {
                let n = (n as usize).min(buf.len()).min(read.buf.len());
                buf[..n].copy_from_slice(&read.buf[..n]);
                read.state = ReadState::Idle;
                return Some(n);
            }
        }
        None
    }

    fn feature_col(&self) -> Result<&Col> {
        self.cols
            .iter()
            .find(|c| c.caps.feature_len > 0)
            .ok_or(Error::Unsupported)
    }
}

impl HidTransport for WinHid {
    fn info(&self) -> &HidInfo {
        &self.info
    }

    fn write_output(&mut self, report: &[u8]) -> Result<()> {
        let col = self
            .cols
            .iter()
            .find(|c| c.io && usize::from(c.caps.output_len) == report.len())
            .ok_or_else(|| {
                Error::Protocol(format!(
                    "no collection accepts {}-byte output reports",
                    report.len()
                ))
            })?;
        // SAFETY: manual-reset event for this write only.
        let event = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        if event.is_null() {
            return Err(Error::Io(io::Error::last_os_error()));
        }
        let _event_guard = HandleGuard(event);
        // SAFETY: OVERLAPPED is a plain C struct; it lives on this stack frame
        // until the write has completed or was cancelled and waited for.
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = event;
        let mut written = 0u32;
        // SAFETY: `report` and `ov` outlive the I/O (we wait below).
        let ok = unsafe {
            WriteFile(
                col.handle,
                report.as_ptr(),
                report.len() as u32,
                &mut written,
                &mut ov,
            )
        } != 0;
        if !ok {
            // SAFETY: right after WriteFile on this thread.
            let code = unsafe { GetLastError() };
            if code != ERROR_IO_PENDING {
                return Err(Error::Io(io::Error::from_raw_os_error(code as i32)));
            }
            // SAFETY: waits on our own event.
            let rc = unsafe { WaitForMultipleObjects(1, &event, 0, WRITE_TIMEOUT_MS) };
            if rc == WAIT_TIMEOUT {
                // SAFETY: cancels our own write and waits until Windows released `ov`.
                unsafe {
                    CancelIoEx(col.handle, &ov);
                    GetOverlappedResult(col.handle, &ov, &mut written, 1);
                }
                return Err(Error::Timeout);
            }
            // SAFETY: the write has completed.
            if unsafe { GetOverlappedResult(col.handle, &ov, &mut written, 0) } == 0 {
                return Err(Error::Io(io::Error::last_os_error()));
            }
        }
        Ok(())
    }

    fn read_input(&mut self, buf: &mut [u8], timeout: Duration) -> Result<Option<usize>> {
        for col in &mut self.cols {
            col.arm()?;
        }
        if let Some(n) = self.take_ready(buf) {
            return Ok(Some(n));
        }
        let pending: Vec<(usize, HANDLE)> = self
            .cols
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                c.read
                    .as_ref()
                    .filter(|r| r.state == ReadState::Pending)
                    .map(|r| (i, r.ov.hEvent))
            })
            .collect();
        if pending.is_empty() {
            return Ok(None);
        }
        let events: Vec<HANDLE> = pending.iter().map(|(_, e)| *e).collect();
        let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: all events are valid manual-reset events owned by our reads.
        let rc = unsafe { WaitForMultipleObjects(events.len() as u32, events.as_ptr(), 0, millis) };
        if rc == WAIT_TIMEOUT {
            return Ok(None);
        }
        let index = rc.wrapping_sub(WAIT_OBJECT_0) as usize;
        let Some(&(col_index, _)) = pending.get(index) else {
            return Err(Error::Io(io::Error::last_os_error()));
        };
        self.cols[col_index].complete()?;
        Ok(self.take_ready(buf))
    }

    fn set_feature(&mut self, report: &[u8]) -> Result<()> {
        let col = self.feature_col()?;
        let mut data = report.to_vec();
        data.resize(usize::from(col.caps.feature_len).max(report.len()), 0);
        // SAFETY: `data` is valid for its length.
        let ok = unsafe {
            HidD_SetFeature(
                col.handle,
                data.as_ptr().cast::<c_void>(),
                data.len() as u32,
            )
        };
        if ok {
            Ok(())
        } else {
            Err(Error::Io(io::Error::last_os_error()))
        }
    }

    fn get_feature(&mut self, buf: &mut [u8]) -> Result<usize> {
        let col = self.feature_col()?;
        let mut data = vec![0u8; usize::from(col.caps.feature_len)];
        if let (Some(id), Some(first)) = (buf.first(), data.first_mut()) {
            *first = *id;
        }
        // SAFETY: `data` holds a full feature report.
        let ok = unsafe {
            HidD_GetFeature(
                col.handle,
                data.as_mut_ptr().cast::<c_void>(),
                data.len() as u32,
            )
        };
        if !ok {
            return Err(Error::Io(io::Error::last_os_error()));
        }
        let n = data.len().min(buf.len());
        buf[..n].copy_from_slice(&data[..n]);
        Ok(n)
    }
}

impl Drop for WinHid {
    fn drop(&mut self) {
        for col in &mut self.cols {
            if let Some(read) = col.read.take() {
                let mut done = 0u32;
                // SAFETY: cancel our pending read and wait until Windows no longer
                // touches the buffer; then release the event.
                unsafe {
                    if read.state == ReadState::Pending {
                        CancelIoEx(col.handle, &read.ov);
                        GetOverlappedResult(col.handle, &read.ov, &mut done, 1);
                    }
                    CloseHandle(read.ov.hEvent);
                }
            }
            // SAFETY: we own the handle.
            unsafe { CloseHandle(col.handle) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_interface_numbers() {
        assert_eq!(
            interface_number(r"HID\VID_046D&PID_C547&MI_02&COL01\8&2A&0&0000"),
            Some(2)
        );
        assert_eq!(interface_number(r"HID\VID_046D&PID_C547\7&1"), None);
    }

    #[test]
    fn anon_ids_are_stable_and_distinct() {
        assert_eq!(fnv1a(b"USB\\X"), fnv1a(b"USB\\X"));
        assert_ne!(fnv1a(b"USB\\X"), fnv1a(b"USB\\Y"));
    }

    #[test]
    fn enumeration_does_not_fail() {
        // Runs on CI runners without HID devices as well.
        let devices = enumerate().unwrap();
        for d in devices {
            assert!(!d.info.collections.is_empty());
        }
    }
}
