use std::ffi::c_void;
use std::ptr;

use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, HICON, ICONINFO,
};

/// An `HICON` that is destroyed when dropped.
#[derive(Debug)]
pub struct OwnedIcon(HICON);

impl OwnedIcon {
    /// Creates an icon from `size` × `size` BGRA pixels with straight alpha.
    pub fn from_bgra(size: u32, bgra: &[u8]) -> Option<Self> {
        let dim = i32::try_from(size).ok()?;
        if bgra.len() != (size * size * 4) as usize {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: dim,
                biHeight: -dim,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [Default::default()],
        };
        let mut bits: *mut c_void = ptr::null_mut();
        // SAFETY: a null HDC is allowed with DIB_RGB_COLORS; `bits` receives the pixel memory.
        let color = unsafe {
            CreateDIBSection(
                ptr::null_mut(),
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                ptr::null_mut(),
                0,
            )
        };
        if color.is_null() || bits.is_null() {
            return None;
        }
        // SAFETY: the DIB holds exactly `bgra.len()` bytes (checked above).
        unsafe { ptr::copy_nonoverlapping(bgra.as_ptr(), bits.cast::<u8>(), bgra.len()) };

        // The monochrome mask is ignored for 32-bit icons with alpha, but required.
        let stride = size.div_ceil(16) as usize * 2;
        let zeros = vec![0u8; stride * size as usize];
        // SAFETY: `zeros` holds one WORD-aligned row per scanline.
        let mask = unsafe { CreateBitmap(dim, dim, 1, 1, zeros.as_ptr().cast::<c_void>()) };

        let icon_info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        // SAFETY: both bitmaps are valid; CreateIconIndirect copies them.
        let icon = unsafe { CreateIconIndirect(&icon_info) };
        // SAFETY: we own both bitmaps and no longer need them.
        unsafe {
            DeleteObject(color);
            DeleteObject(mask);
        }
        (!icon.is_null()).then_some(OwnedIcon(icon))
    }

    pub fn handle(&self) -> HICON {
        self.0
    }
}

impl Drop for OwnedIcon {
    fn drop(&mut self) {
        // SAFETY: we own the icon and destroy it exactly once.
        unsafe { DestroyIcon(self.0) };
    }
}
