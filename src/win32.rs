use std::num::NonZeroIsize;
use std::path::{Path, PathBuf};

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle,
    RawWindowHandle, Win32WindowHandle, WindowHandle, WindowsDisplayHandle,
};

#[derive(Clone, Copy)]
pub struct HwndHandle(pub usize);

impl HasWindowHandle for HwndHandle {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let Some(hwnd) = NonZeroIsize::new(self.0 as isize) else {
            return Err(HandleError::Unavailable);
        };
        let handle = Win32WindowHandle::new(hwnd);
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(handle)) })
    }
}

impl HasDisplayHandle for HwndHandle {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(unsafe {
            DisplayHandle::borrow_raw(RawDisplayHandle::Windows(WindowsDisplayHandle::new()))
        })
    }
}

pub fn extract_hwnd(window: &gpui::Window) -> Option<HwndHandle> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(HwndHandle(win32.hwnd.get() as usize)),
        _ => None,
    }
}

/// Returns the Windows UI locale name (e.g., `"ja-JP"`, `"en-US"`).
pub fn system_locale_name() -> String {
    #[cfg(target_os = "windows")]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetUserDefaultLocaleName(lp_locale_name: *mut u16, cch_locale_name: i32) -> i32;
        }
        let mut buf = [0u16; 85];
        let len = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
        if len > 1 {
            let end = (len as usize).saturating_sub(1).min(buf.len());
            return String::from_utf16_lossy(&buf[..end]);
        }
        "en-US".to_string()
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var("LANG").unwrap_or_else(|_| "en-US".to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WinRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub maximized: bool,
}

/// Switches the main window into a compact `HWND_TOPMOST` mini sticky note positioned near
/// the top-right of the current monitor work area, returning its previous normal rect.
pub fn enter_mini_sticky_window(
    hwnd: HwndHandle,
    logical_w: f32,
    logical_h: f32,
) -> Option<WinRect> {
    #[cfg(target_os = "windows")]
    {
        const HWND_TOPMOST: isize = -1;
        const SW_RESTORE: i32 = 9;
        const SWP_SHOWWINDOW: u32 = 0x0040;
        const MONITOR_DEFAULTTONEAREST: u32 = 2;

        #[repr(C)]
        #[derive(Clone, Copy, Default)]
        struct Rect {
            left: i32,
            top: i32,
            right: i32,
            bottom: i32,
        }

        #[repr(C)]
        struct MonitorInfo {
            cb_size: u32,
            rc_monitor: Rect,
            rc_work: Rect,
            dw_flags: u32,
        }

        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetWindowRect(hwnd: isize, lp_rect: *mut Rect) -> i32;
            fn IsZoomed(hwnd: isize) -> i32;
            fn ShowWindow(hwnd: isize, n_cmd_show: i32) -> i32;
            fn GetDpiForWindow(hwnd: isize) -> u32;
            fn MonitorFromWindow(hwnd: isize, dw_flags: u32) -> isize;
            fn GetMonitorInfoW(hmonitor: isize, lpmi: *mut MonitorInfo) -> i32;
            fn SetWindowPos(
                hwnd: isize,
                hwnd_insert_after: isize,
                x: i32,
                y: i32,
                cx: i32,
                cy: i32,
                u_flags: u32,
            ) -> i32;
        }

        let raw = hwnd.0 as isize;
        let mut cur = Rect::default();
        if unsafe { GetWindowRect(raw, &mut cur) } == 0 {
            return None;
        }
        let maximized = unsafe { IsZoomed(raw) } != 0;
        let saved = WinRect {
            x: cur.left,
            y: cur.top,
            w: (cur.right - cur.left).max(400),
            h: (cur.bottom - cur.top).max(300),
            maximized,
        };

        if maximized {
            unsafe {
                ShowWindow(raw, SW_RESTORE);
            }
        }

        let dpi = unsafe { GetDpiForWindow(raw) };
        let scale = if dpi >= 96 { dpi as f32 / 96.0 } else { 1.0 };
        let phys_w = (logical_w * scale).round() as i32;
        let phys_h = (logical_h * scale).round() as i32;
        let margin = (24.0 * scale).round() as i32;

        let mut target_x = cur.left;
        let mut target_y = cur.top;
        let hmon = unsafe { MonitorFromWindow(raw, MONITOR_DEFAULTTONEAREST) };
        if hmon != 0 {
            let mut mi = MonitorInfo {
                cb_size: std::mem::size_of::<MonitorInfo>() as u32,
                rc_monitor: Rect::default(),
                rc_work: Rect::default(),
                dw_flags: 0,
            };
            if unsafe { GetMonitorInfoW(hmon, &mut mi) } != 0 {
                let work = mi.rc_work;
                target_x = (work.right - phys_w - margin).max(work.left + margin);
                target_y = (work.top + margin).min((work.bottom - phys_h).max(work.top));
            }
        }

        unsafe {
            SetWindowPos(
                raw,
                HWND_TOPMOST,
                target_x,
                target_y,
                phys_w,
                phys_h,
                SWP_SHOWWINDOW,
            );
        }
        Some(saved)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd, logical_w, logical_h);
        None
    }
}

/// Restores the main window from topmost mini sticky mode back to its normal position/size.
pub fn exit_mini_sticky_window(hwnd: HwndHandle, saved: Option<WinRect>) {
    #[cfg(target_os = "windows")]
    {
        const HWND_NOTOPMOST: isize = -2;
        const SW_MAXIMIZE: i32 = 3;
        const SWP_NOMOVE: u32 = 0x0002;
        const SWP_NOSIZE: u32 = 0x0001;
        const SWP_SHOWWINDOW: u32 = 0x0040;

        #[link(name = "user32")]
        unsafe extern "system" {
            fn ShowWindow(hwnd: isize, n_cmd_show: i32) -> i32;
            fn SetWindowPos(
                hwnd: isize,
                hwnd_insert_after: isize,
                x: i32,
                y: i32,
                cx: i32,
                cy: i32,
                u_flags: u32,
            ) -> i32;
        }

        let raw = hwnd.0 as isize;
        match saved {
            Some(r) => unsafe {
                SetWindowPos(raw, HWND_NOTOPMOST, r.x, r.y, r.w, r.h, SWP_SHOWWINDOW);
                if r.maximized {
                    ShowWindow(raw, SW_MAXIMIZE);
                }
            },
            None => unsafe {
                SetWindowPos(
                    raw,
                    HWND_NOTOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
            },
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (hwnd, saved);
    }
}

/// Restores (if minimized) and brings the window to the foreground for global hotkey capture.
pub fn bring_window_to_foreground(hwnd: HwndHandle) {
    #[cfg(target_os = "windows")]
    {
        const SW_RESTORE: i32 = 9;
        const SW_SHOW: i32 = 5;

        #[link(name = "user32")]
        unsafe extern "system" {
            fn IsIconic(hwnd: isize) -> i32;
            fn ShowWindow(hwnd: isize, n_cmd_show: i32) -> i32;
            fn SetForegroundWindow(hwnd: isize) -> i32;
            fn BringWindowToTop(hwnd: isize) -> i32;
        }

        let raw = hwnd.0 as isize;
        unsafe {
            if IsIconic(raw) != 0 {
                ShowWindow(raw, SW_RESTORE);
            } else {
                ShowWindow(raw, SW_SHOW);
            }
            BringWindowToTop(raw);
            SetForegroundWindow(raw);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = hwnd;
    }
}

/// Opens a file with the default OS application safely without shell interpretation or console flash.
pub fn open_in_default_editor(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("File does not exist: {}", path.display()));
    }
    #[cfg(target_os = "windows")]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;

        #[link(name = "shell32")]
        unsafe extern "system" {
            fn ShellExecuteW(
                hwnd: isize,
                lp_operation: *const u16,
                lp_file: *const u16,
                lp_parameters: *const u16,
                lp_directory: *const u16,
                n_show_cmd: i32,
            ) -> isize;
        }

        fn to_wide_null(s: &OsStr) -> Vec<u16> {
            s.encode_wide().chain(std::iter::once(0)).collect()
        }

        const SW_SHOWNORMAL: i32 = 1;
        let op = to_wide_null(OsStr::new("open"));
        let file = to_wide_null(path.as_os_str());
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| to_wide_null(p.as_os_str()));
        let dir_ptr = dir.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());

        let result = unsafe {
            ShellExecuteW(
                0,
                op.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                dir_ptr,
                SW_SHOWNORMAL,
            )
        };
        if result <= 32 {
            return Err(format!(
                "Failed to open file in default editor (ShellExecuteW code {result})"
            ));
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Failed to open file: {e}"))?;
        Ok(())
    }
}

#[cfg(feature = "offline")]
/// Opens an `https://` or `http://` URL in the user's default browser.
pub fn open_url_in_browser(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("Only https:// or http:// URLs can be opened.".into());
    }
    #[cfg(target_os = "windows")]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;

        #[link(name = "shell32")]
        unsafe extern "system" {
            fn ShellExecuteW(
                hwnd: isize,
                lp_operation: *const u16,
                lp_file: *const u16,
                lp_parameters: *const u16,
                lp_directory: *const u16,
                n_show_cmd: i32,
            ) -> isize;
        }

        fn to_wide_null(s: &OsStr) -> Vec<u16> {
            s.encode_wide().chain(std::iter::once(0)).collect()
        }

        const SW_SHOWNORMAL: i32 = 1;
        let op = to_wide_null(OsStr::new("open"));
        let target = to_wide_null(OsStr::new(url));
        let res = unsafe {
            ShellExecuteW(
                0,
                op.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        if res <= 32 {
            return Err(format!("Failed to open browser (code {res})"));
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("Failed to open browser: {e}"))?;
        Ok(())
    }
}

pub enum ClipboardPaste {
    Files(Vec<PathBuf>),
    ImagePng(Vec<u8>),
    Empty,
    OpenFailed,
}

/// Reads either copied file paths (`CF_HDROP`) or an image (`PNG` / `CF_DIBV5` / `CF_DIB`)
/// from the Windows clipboard without extra crates.
pub fn read_clipboard_image_or_files() -> ClipboardPaste {
    #[cfg(target_os = "windows")]
    {
        use std::ffi::c_void;
        use std::time::Duration;

        const CF_DIB: u32 = 8;
        const CF_HDROP: u32 = 15;
        const CF_DIBV5: u32 = 17;

        #[link(name = "user32")]
        unsafe extern "system" {
            fn OpenClipboard(hwnd: isize) -> i32;
            fn CloseClipboard() -> i32;
            fn IsClipboardFormatAvailable(format: u32) -> i32;
            fn GetClipboardData(format: u32) -> *mut c_void;
            fn RegisterClipboardFormatW(lpsz_format: *const u16) -> u32;
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GlobalLock(hmem: *mut c_void) -> *mut u8;
            fn GlobalUnlock(hmem: *mut c_void) -> i32;
            fn GlobalSize(hmem: *mut c_void) -> usize;
        }
        #[link(name = "shell32")]
        unsafe extern "system" {
            fn DragQueryFileW(
                hdrop: *mut c_void,
                i_file: u32,
                lpsz_file: *mut u16,
                cch: u32,
            ) -> u32;
        }

        struct ClipboardGuard;
        impl Drop for ClipboardGuard {
            fn drop(&mut self) {
                unsafe {
                    CloseClipboard();
                }
            }
        }

        let mut opened = false;
        for attempt in 0..4 {
            if unsafe { OpenClipboard(0) } != 0 {
                opened = true;
                break;
            }
            if attempt < 3 {
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        if !opened {
            return ClipboardPaste::OpenFailed;
        }
        let _guard = ClipboardGuard;

        // 1) File list (CF_HDROP)
        if unsafe { IsClipboardFormatAvailable(CF_HDROP) } != 0 {
            let hdrop = unsafe { GetClipboardData(CF_HDROP) };
            if !hdrop.is_null() {
                let count = unsafe { DragQueryFileW(hdrop, u32::MAX, std::ptr::null_mut(), 0) };
                let mut paths = Vec::with_capacity(count as usize);
                for i in 0..count {
                    let len = unsafe { DragQueryFileW(hdrop, i, std::ptr::null_mut(), 0) };
                    if len == 0 {
                        continue;
                    }
                    let mut buf = vec![0u16; (len as usize) + 1];
                    let written = unsafe { DragQueryFileW(hdrop, i, buf.as_mut_ptr(), len + 1) };
                    if written > 0 {
                        let s = String::from_utf16_lossy(&buf[..written as usize]);
                        paths.push(PathBuf::from(s));
                    }
                }
                if !paths.is_empty() {
                    return ClipboardPaste::Files(paths);
                }
            }
        }

        // 2) Registered "PNG" format
        let png_fmt_name: Vec<u16> = "PNG".encode_utf16().chain(std::iter::once(0)).collect();
        let cf_png = unsafe { RegisterClipboardFormatW(png_fmt_name.as_ptr()) };
        if cf_png != 0 && unsafe { IsClipboardFormatAvailable(cf_png) } != 0 {
            let hmem = unsafe { GetClipboardData(cf_png) };
            if !hmem.is_null() {
                let size = unsafe { GlobalSize(hmem) };
                let ptr = unsafe { GlobalLock(hmem) };
                if !ptr.is_null() {
                    let bytes = (size > 8)
                        .then(|| unsafe { std::slice::from_raw_parts(ptr, size) }.to_vec());
                    unsafe { GlobalUnlock(hmem) };
                    if let Some(png_bytes) = bytes {
                        return ClipboardPaste::ImagePng(png_bytes);
                    }
                }
            }
        }

        // 3) CF_DIBV5 or CF_DIB -> RGBA -> PNG
        for fmt in [CF_DIBV5, CF_DIB] {
            if unsafe { IsClipboardFormatAvailable(fmt) } != 0 {
                let hmem = unsafe { GetClipboardData(fmt) };
                if !hmem.is_null() {
                    let size = unsafe { GlobalSize(hmem) };
                    let ptr = unsafe { GlobalLock(hmem) };
                    if !ptr.is_null() {
                        let dib = (size >= 40)
                            .then(|| unsafe { std::slice::from_raw_parts(ptr, size) }.to_vec());
                        unsafe { GlobalUnlock(hmem) };
                        if let Some(dib_bytes) = dib
                            && let Ok((w, h, rgba)) = decode_dib_to_rgba(&dib_bytes)
                        {
                            return ClipboardPaste::ImagePng(
                                crate::attachments::encode_rgba_to_png(w, h, &rgba),
                            );
                        }
                    }
                }
            }
        }

        ClipboardPaste::Empty
    }
    #[cfg(not(target_os = "windows"))]
    {
        ClipboardPaste::Empty
    }
}

fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let slice = buf.get(off..off + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let slice = buf.get(off..off + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_i32_le(buf: &[u8], off: usize) -> Option<i32> {
    let slice = buf.get(off..off + 4)?;
    Some(i32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn extract_masked_channel(pixel: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let max_val = mask >> shift;
    if max_val == 0 {
        return 0;
    }
    let raw = (pixel & mask) >> shift;
    if max_val == 255 {
        raw as u8
    } else {
        ((u64::from(raw) * 255 + u64::from(max_val) / 2) / u64::from(max_val)) as u8
    }
}

/// Decodes a Windows `CF_DIB` or `CF_DIBV5` payload (32-bit or 24-bit) into RGBA8 pixels.
pub fn decode_dib_to_rgba(dib: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    const BI_RGB: u32 = 0;
    const BI_BITFIELDS: u32 = 3;
    const MAX_DIM: u32 = 8_192;

    if dib.len() < 40 {
        return Err("DIB payload shorter than BITMAPINFOHEADER".to_string());
    }
    let header_size = read_u32_le(dib, 0).ok_or("Missing biSize")? as usize;
    if header_size < 40 || header_size > dib.len() {
        return Err("Invalid DIB header size".to_string());
    }
    let raw_w = read_i32_le(dib, 4).ok_or("Missing biWidth")?;
    let raw_h = read_i32_le(dib, 8).ok_or("Missing biHeight")?;
    if raw_w <= 0 || raw_h == 0 || raw_h == i32::MIN {
        return Err("Invalid DIB dimensions".to_string());
    }
    let width = raw_w as u32;
    let top_down = raw_h < 0;
    let height = raw_h.unsigned_abs();
    if width > MAX_DIM || height > MAX_DIM {
        return Err("DIB dimensions exceed safety limit".to_string());
    }

    let bpp = read_u16_le(dib, 14).ok_or("Missing biBitCount")?;
    let compression = read_u32_le(dib, 16).ok_or("Missing biCompression")?;
    let colors_used = read_u32_le(dib, 32).ok_or("Missing biClrUsed")?;

    if bpp == 32 && (compression == BI_RGB || compression == BI_BITFIELDS) {
        let (r_mask, g_mask, b_mask, a_mask, extra_masks_bytes) = if compression == BI_RGB {
            (0x00FF_0000, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000, 0usize)
        } else if header_size >= 52 {
            let rm = read_u32_le(dib, 40).ok_or("Missing R mask")?;
            let gm = read_u32_le(dib, 44).ok_or("Missing G mask")?;
            let bm = read_u32_le(dib, 48).ok_or("Missing B mask")?;
            let am = if header_size >= 56 {
                read_u32_le(dib, 52).unwrap_or(0)
            } else {
                0
            };
            if rm == 0 && gm == 0 && bm == 0 {
                (0x00FF_0000, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000, 0usize)
            } else {
                (rm, gm, bm, am, 0usize)
            }
        } else {
            let rm = read_u32_le(dib, header_size).ok_or("Missing R mask")?;
            let gm = read_u32_le(dib, header_size + 4).ok_or("Missing G mask")?;
            let bm = read_u32_le(dib, header_size + 8).ok_or("Missing B mask")?;
            (rm, gm, bm, 0u32, 12usize)
        };

        let pixel_offset = header_size
            .checked_add(extra_masks_bytes)
            .and_then(|o| o.checked_add((colors_used as usize).checked_mul(4)?))
            .ok_or("DIB offset overflow")?;
        let row_bytes = (width as usize).checked_mul(4).ok_or("Stride overflow")?;
        let total_pixel_bytes = row_bytes
            .checked_mul(height as usize)
            .ok_or("Size overflow")?;
        let pixels = dib
            .get(pixel_offset..pixel_offset.checked_add(total_pixel_bytes).ok_or("End overflow")?)
            .ok_or("Truncated 32-bit DIB pixel data")?;

        let mut rgba = vec![0u8; total_pixel_bytes];
        let mut any_nonzero_alpha = false;
        let has_alpha_mask = a_mask != 0;

        for dst_y in 0..height as usize {
            let src_y = if top_down {
                dst_y
            } else {
                (height as usize - 1) - dst_y
            };
            let src_row = &pixels[src_y * row_bytes..(src_y + 1) * row_bytes];
            let dst_row = &mut rgba[dst_y * row_bytes..(dst_y + 1) * row_bytes];

            for (src_px, dst_px) in src_row
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst_row.as_chunks_mut::<4>().0.iter_mut())
            {
                let word = u32::from_le_bytes(*src_px);
                let a = if has_alpha_mask {
                    extract_masked_channel(word, a_mask)
                } else {
                    255
                };
                if a != 0 {
                    any_nonzero_alpha = true;
                }
                dst_px[0] = extract_masked_channel(word, r_mask);
                dst_px[1] = extract_masked_channel(word, g_mask);
                dst_px[2] = extract_masked_channel(word, b_mask);
                dst_px[3] = a;
            }
        }

        if has_alpha_mask && !any_nonzero_alpha {
            for px in rgba.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
        }
        return Ok((width, height, rgba));
    }

    if bpp == 24 && compression == BI_RGB {
        let pixel_offset = header_size
            .checked_add((colors_used as usize).checked_mul(4).ok_or("Palette overflow")?)
            .ok_or("DIB offset overflow")?;
        let src_stride = ((width as usize).checked_mul(3).ok_or("Stride overflow")? + 3) & !3;
        let total_src = src_stride
            .checked_mul(height as usize)
            .ok_or("Size overflow")?;
        let pixels = dib
            .get(pixel_offset..pixel_offset.checked_add(total_src).ok_or("End overflow")?)
            .ok_or("Truncated 24-bit DIB pixel data")?;

        let mut rgba = vec![255u8; (width as usize) * (height as usize) * 4];
        for dst_y in 0..height as usize {
            let src_y = if top_down {
                dst_y
            } else {
                (height as usize - 1) - dst_y
            };
            let src_row = &pixels[src_y * src_stride..src_y * src_stride + (width as usize) * 3];
            let dst_row = &mut rgba[dst_y * (width as usize) * 4..(dst_y + 1) * (width as usize) * 4];
            for x in 0..width as usize {
                dst_row[x * 4] = src_row[x * 3 + 2];
                dst_row[x * 4 + 1] = src_row[x * 3 + 1];
                dst_row[x * 4 + 2] = src_row[x * 3];
                dst_row[x * 4 + 3] = 255;
            }
        }
        return Ok((width, height, rgba));
    }

    Err(format!("Unsupported DIB format ({bpp}bpp, comp={compression})"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_in_default_editor_rejects_missing_file() {
        let missing = std::env::temp_dir().join("boarddesk_nonexistent_a&b.md");
        let _ = std::fs::remove_file(&missing);
        let err = open_in_default_editor(&missing).unwrap_err();
        assert!(err.contains("does not exist"));
    }

    #[test]
    fn decode_24bit_dib_produces_valid_rgba() {
        // Minimal 2x1 24-bit BI_RGB DIB (BGR pixels + 2-byte row padding)
        let mut dib = vec![0u8; 40 + 8];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes()); // biSize
        dib[4..8].copy_from_slice(&2i32.to_le_bytes()); // biWidth = 2
        dib[8..12].copy_from_slice(&1i32.to_le_bytes()); // biHeight = 1
        dib[12..14].copy_from_slice(&1u16.to_le_bytes()); // biPlanes
        dib[14..16].copy_from_slice(&24u16.to_le_bytes()); // biBitCount = 24
        // Pixel 0: B=10, G=20, R=30; Pixel 1: B=40, G=50, R=60
        dib[40..46].copy_from_slice(&[10, 20, 30, 40, 50, 60]);

        let (w, h, rgba) = decode_dib_to_rgba(&dib).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(rgba, vec![30, 20, 10, 255, 60, 50, 40, 255]);
    }
}
