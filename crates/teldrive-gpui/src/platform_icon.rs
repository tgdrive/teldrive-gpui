//! Platform-specific runtime window icon setup.
//!
//! - **Windows**: Applies the embedded `.ico` resource via `WM_SETICON` at DPI-scaled
//!   `SM_CXICON` / `SM_CXSMICON` sizes and refreshes it on `WM_DPICHANGED`.
//! - **Linux (X11)**: Sets `_NET_WM_ICON` from the embedded 256×256 PNG so X11 window
//!   managers and taskbars show the Teldrive icon even when launched outside a `.desktop` file.
//!   (Wayland compositors resolve the icon from `app_id` + `.desktop` + hicolor icons.)
//! - **macOS**: No-op at runtime; macOS loads `teldrive.icns` from `Teldrive.app/Contents/Resources`.

use gpui::Window;

pub fn apply_window_icon(window: &Window) {
    #[cfg(target_os = "windows")]
    windows_impl::apply_window_icon(window);

    #[cfg(target_os = "linux")]
    linux_impl::apply_window_icon(window);

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    let _ = window;
}

#[cfg(target_os = "windows")]
mod windows_impl {
    use std::ffi::c_void;

    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    type Hwnd = *mut c_void;
    type Hinstance = *mut c_void;
    type Handle = *mut c_void;
    type Wparam = usize;
    type Lparam = isize;
    type Lresult = isize;
    type SubclassProc = unsafe extern "system" fn(
        hwnd: Hwnd,
        msg: u32,
        wparam: Wparam,
        lparam: Lparam,
        uid_subclass: usize,
        dw_ref_data: usize,
    ) -> Lresult;

    const IMAGE_ICON: u32 = 1;
    const LR_SHARED: u32 = 0x0000_8000;
    const WM_SETICON: u32 = 0x0080;
    const WM_NCDESTROY: u32 = 0x0082;
    const WM_DPICHANGED: u32 = 0x02E0;
    const ICON_SMALL: Wparam = 0;
    const ICON_BIG: Wparam = 1;
    const SM_CXICON: i32 = 11;
    const SM_CXSMICON: i32 = 49;
    const ICON_SUBCLASS_ID: usize = 0x5444_4943; // "TDIC"

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> Hinstance;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn LoadImageW(
            hinst: Hinstance,
            name: *const u16,
            r#type: u32,
            cx: i32,
            cy: i32,
            fu_load: u32,
        ) -> Handle;
        fn SendMessageW(hwnd: Hwnd, msg: u32, wparam: Wparam, lparam: Lparam) -> Lresult;
        fn GetDpiForWindow(hwnd: Hwnd) -> u32;
        fn GetSystemMetricsForDpi(n_index: i32, dpi: u32) -> i32;
    }

    #[link(name = "comctl32")]
    unsafe extern "system" {
        fn SetWindowSubclass(
            hwnd: Hwnd,
            pfn_subclass: SubclassProc,
            uid_subclass: usize,
            dw_ref_data: usize,
        ) -> i32;
        fn DefSubclassProc(hwnd: Hwnd, msg: u32, wparam: Wparam, lparam: Lparam) -> Lresult;
        fn RemoveWindowSubclass(
            hwnd: Hwnd,
            pfn_subclass: SubclassProc,
            uid_subclass: usize,
        ) -> i32;
    }

    unsafe fn set_icons_for_dpi(hwnd: Hwnd, dpi: u32) {
        let dpi = if dpi == 0 { 96 } else { dpi };
        let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
        if hinst.is_null() {
            return;
        }
        // `winresource` embeds the primary icon at integer resource ID 1.
        let res_id = 1usize as *const u16;
        let big_size = unsafe { GetSystemMetricsForDpi(SM_CXICON, dpi) }.max(32);
        let small_size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) }.max(16);

        let big_icon =
            unsafe { LoadImageW(hinst, res_id, IMAGE_ICON, big_size, big_size, LR_SHARED) };
        if !big_icon.is_null() {
            unsafe {
                SendMessageW(hwnd, WM_SETICON, ICON_BIG, big_icon as isize);
            }
        }
        let small_icon =
            unsafe { LoadImageW(hinst, res_id, IMAGE_ICON, small_size, small_size, LR_SHARED) };
        if !small_icon.is_null() {
            unsafe {
                SendMessageW(hwnd, WM_SETICON, ICON_SMALL, small_icon as isize);
            }
        }
    }

    unsafe extern "system" fn icon_subclass_proc(
        hwnd: Hwnd,
        msg: u32,
        wparam: Wparam,
        lparam: Lparam,
        uid_subclass: usize,
        _dw_ref_data: usize,
    ) -> Lresult {
        match msg {
            WM_DPICHANGED => {
                let new_dpi = (wparam & 0xFFFF) as u32;
                unsafe { set_icons_for_dpi(hwnd, new_dpi) };
            }
            WM_NCDESTROY => {
                unsafe {
                    RemoveWindowSubclass(hwnd, icon_subclass_proc, uid_subclass);
                }
            }
            _ => {}
        }
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    pub fn apply_window_icon(window: &Window) {
        let Ok(handle) = HasWindowHandle::window_handle(window) else {
            return;
        };
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return;
        };
        let hwnd = win32.hwnd.get() as Hwnd;
        if hwnd.is_null() {
            return;
        }
        unsafe {
            let dpi = GetDpiForWindow(hwnd);
            set_icons_for_dpi(hwnd, dpi);
            SetWindowSubclass(hwnd, icon_subclass_proc, ICON_SUBCLASS_ID, 0);
        }
    }
}

#[cfg(target_os = "linux")]
mod linux_impl {
    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode};
    use x11rb::wrapper::ConnectionExt as _;

    const ICON_PNG: &[u8] = include_bytes!("../../../packaging/icons/teldrive-256.png");

    pub fn apply_window_icon(window: &Window) {
        let Ok(handle) = HasWindowHandle::window_handle(window) else {
            return;
        };
        let x11_window: u32 = match handle.as_raw() {
            RawWindowHandle::Xlib(h) => h.window as u32,
            RawWindowHandle::Xcb(h) => h.window.get(),
            _ => return,
        };
        if x11_window == 0 {
            return;
        }
        let Ok(img) = image::load_from_memory(ICON_PNG) else {
            return;
        };
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        let mut argb = Vec::with_capacity(2 + (w as usize) * (h as usize));
        argb.push(w);
        argb.push(h);
        for px in rgba.pixels() {
            let [r, g, b, a] = px.0;
            argb.push(
                ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32),
            );
        }

        let Ok((conn, _)) = x11rb::connect(None) else {
            return;
        };
        let Ok(cookie) = conn.intern_atom(false, b"_NET_WM_ICON") else {
            return;
        };
        let Ok(reply) = cookie.reply() else {
            return;
        };
        let _ = conn.change_property32(
            PropMode::REPLACE,
            x11_window,
            reply.atom,
            AtomEnum::CARDINAL,
            &argb,
        );
        let _ = conn.flush();
    }
}
