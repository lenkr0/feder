//! HTTP GET with WinHTTP (built into Windows, follows redirects, uses the
//! system proxy and TLS). Blocking; call it from a background thread.

use std::ffi::c_void;
use std::ptr;

use windows_sys::Win32::Networking::WinHttp::{
    URL_COMPONENTS, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_INTERNET_SCHEME_HTTPS, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts,
};

use crate::to_wide;

/// Timeouts for name resolution, connecting, sending and each receive (ms).
const TIMEOUT_MS: i32 = 30_000;

/// A failed request.
#[derive(Debug)]
pub enum HttpError {
    /// The URL could not be read.
    BadUrl,
    /// A WinHTTP call failed (Windows error code).
    Network(u32),
    /// The server answered with this status code.
    Status(u16),
    /// The body is larger than allowed.
    TooLarge,
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HttpError::BadUrl => f.write_str("invalid URL"),
            HttpError::Network(code) => write!(f, "network error {code}"),
            HttpError::Status(code) => write!(f, "server answered {code}"),
            HttpError::TooLarge => f.write_str("the download is larger than expected"),
        }
    }
}

impl std::error::Error for HttpError {}

struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the handle came from WinHTTP and is closed once.
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

fn last_error() -> HttpError {
    HttpError::Network(std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32)
}

fn ok(handle: *mut c_void) -> Result<Handle, HttpError> {
    if handle.is_null() {
        Err(last_error())
    } else {
        Ok(Handle(handle))
    }
}

/// Downloads `url` (http or https) into memory. Fails with
/// [`HttpError::TooLarge`] beyond `max_len` bytes; `progress` gets the
/// bytes received so far.
pub fn get(
    url: &str,
    user_agent: &str,
    max_len: u64,
    progress: &mut dyn FnMut(u64),
) -> Result<Vec<u8>, HttpError> {
    let wide_url = to_wide(url);
    let mut parts = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        // Non-zero lengths ask WinHTTP to point into `wide_url`.
        dwSchemeLength: u32::MAX,
        dwHostNameLength: u32::MAX,
        dwUrlPathLength: u32::MAX,
        dwExtraInfoLength: u32::MAX,
        ..URL_COMPONENTS::default()
    };
    // SAFETY: `wide_url` is NUL-terminated and outlives `parts`, whose
    // pointers point into it.
    if unsafe { WinHttpCrackUrl(wide_url.as_ptr(), 0, 0, &mut parts) } == 0 {
        return Err(HttpError::BadUrl);
    }
    // SAFETY: the cracked pieces point into `wide_url` with the given lengths.
    let piece = |p: *const u16, len: u32| unsafe {
        String::from_utf16_lossy(std::slice::from_raw_parts(p, len as usize))
    };
    let host = to_wide(&piece(parts.lpszHostName, parts.dwHostNameLength));
    let path = to_wide(&format!(
        "{}{}",
        piece(parts.lpszUrlPath, parts.dwUrlPathLength),
        piece(parts.lpszExtraInfo, parts.dwExtraInfoLength)
    ));
    let secure = parts.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS;

    let agent = to_wide(user_agent);
    // SAFETY: strings are NUL-terminated; null proxy arguments use the
    // automatic proxy configuration.
    let session = ok(unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        )
    })?;
    // SAFETY: `session` is a valid session handle.
    unsafe { WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS) };
    // SAFETY: `host` is NUL-terminated.
    let connection = ok(unsafe { WinHttpConnect(session.0, host.as_ptr(), parts.nPort, 0) })?;
    let verb = to_wide("GET");
    // SAFETY: strings are NUL-terminated; null version/referrer/accept types
    // use the defaults.
    let request = ok(unsafe {
        WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            path.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            if secure { WINHTTP_FLAG_SECURE } else { 0 },
        )
    })?;
    // SAFETY: a GET without extra headers or body.
    if unsafe { WinHttpSendRequest(request.0, ptr::null(), 0, ptr::null(), 0, 0, 0) } == 0 {
        return Err(last_error());
    }
    // SAFETY: the request was sent.
    if unsafe { WinHttpReceiveResponse(request.0, ptr::null_mut()) } == 0 {
        return Err(last_error());
    }
    let mut status = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: `status` is a u32 buffer of `size` bytes.
    let queried = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            (&mut status as *mut u32).cast(),
            &mut size,
            ptr::null_mut(),
        )
    };
    if queried == 0 {
        return Err(last_error());
    }
    if status != 200 {
        return Err(HttpError::Status(status as u16));
    }

    let mut body = Vec::new();
    loop {
        let mut available = 0u32;
        // SAFETY: `available` receives the byte count.
        if unsafe { WinHttpQueryDataAvailable(request.0, &mut available) } == 0 {
            return Err(last_error());
        }
        if available == 0 {
            break;
        }
        if body.len() as u64 + u64::from(available) > max_len {
            return Err(HttpError::TooLarge);
        }
        let start = body.len();
        body.resize(start + available as usize, 0);
        let mut read = 0u32;
        // SAFETY: the buffer has `available` free bytes from `start`.
        let done = unsafe {
            WinHttpReadData(
                request.0,
                body[start..].as_mut_ptr().cast(),
                available,
                &mut read,
            )
        };
        if done == 0 {
            return Err(last_error());
        }
        body.truncate(start + read as usize);
        progress(body.len() as u64);
        if read == 0 {
            break;
        }
    }
    Ok(body)
}
