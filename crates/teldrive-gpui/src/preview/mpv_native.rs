//! Native GPU video host surfaces for macOS (`NSView` + Metal/Vulkan via `libmpv` `wid`)
//! and Windows (`HWND` + D3D11/Vulkan via `libmpv` `wid`).
//!
//! Both backends place a native video surface strictly *behind* GPUI's transparent window
//! surface so GPUI's controls/overlays composite smoothly on top while `libmpv` renders
//! directly on the GPU via `vo=gpu-next,gpu` with zero CPU pixel copies.

#![cfg(any(target_os = "macos", target_os = "windows"))]


#[cfg(target_os = "macos")]
mod platform {
    use std::ffi::{c_char, c_double, c_void};
    use std::sync::atomic::{AtomicBool, Ordering};

    type Id = *mut c_void;
    type Sel = *const c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    struct CGPoint {
        x: c_double,
        y: c_double,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    struct CGSize {
        width: c_double,
        height: c_double,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }

    const NS_WINDOW_BELOW: isize = -1;

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn sel_registerName(name: *const c_char) -> Sel;
        fn objc_msgSend();
        #[cfg(target_arch = "x86_64")]
        fn objc_msgSend_stret();
    }

    unsafe fn sel(name: &[u8]) -> Sel {
        unsafe { sel_registerName(name.as_ptr() as *const c_char) }
    }

    unsafe fn msg_id(obj: Id, s: Sel) -> Id {
        let f: unsafe extern "C" fn(Id, Sel) -> Id =
            unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s) }
    }

    unsafe fn msg_void(obj: Id, s: Sel) {
        let f: unsafe extern "C" fn(Id, Sel) =
            unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s) }
    }

    unsafe fn msg_bool(obj: Id, s: Sel) -> bool {
        let f: unsafe extern "C" fn(Id, Sel) -> i8 =
            unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s) != 0 }
    }

    unsafe fn msg_set_bool(obj: Id, s: Sel, val: bool) {
        let f: unsafe extern "C" fn(Id, Sel, i8) =
            unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s, if val { 1 } else { 0 }) }
    }

    unsafe fn msg_init_with_frame(obj: Id, s: Sel, rect: CGRect) -> Id {
        let f: unsafe extern "C" fn(Id, Sel, CGRect) -> Id =
            unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s, rect) }
    }

    unsafe fn msg_set_frame(obj: Id, s: Sel, rect: CGRect) {
        let f: unsafe extern "C" fn(Id, Sel, CGRect) =
            unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s, rect) }
    }

    unsafe fn msg_add_subview_positioned(
        superview: Id,
        s: Sel,
        subview: Id,
        place: isize,
        other: Id,
    ) {
        let f: unsafe extern "C" fn(Id, Sel, Id, isize, Id) =
            unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        unsafe { f(superview, s, subview, place, other) }
    }

    #[cfg(not(target_arch = "x86_64"))]
    unsafe fn msg_frame(obj: Id, s: Sel) -> CGRect {
        let f: unsafe extern "C" fn(Id, Sel) -> CGRect =
            unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s) }
    }

    #[cfg(target_arch = "x86_64")]
    unsafe fn msg_frame(obj: Id, s: Sel) -> CGRect {
        let f: unsafe extern "C" fn(*mut CGRect, Id, Sel) =
            unsafe { std::mem::transmute(objc_msgSend_stret as *const ()) };
        let mut out = CGRect::default();
        unsafe { f(&mut out, obj, s) };
        out
    }

    pub struct NativeMpvSurface {
        gpui_view: Id,
        superview: Id,
        video_view: Id,
        ready: AtomicBool,
    }

    unsafe impl Send for NativeMpvSurface {}

    impl NativeMpvSurface {
        pub fn create_macos(ns_view: usize) -> Result<Self, String> {
            let gpui_view = ns_view as Id;
            if gpui_view.is_null() {
                return Err("AppKit NSView handle is null".to_string());
            }
            unsafe {
                let superview = msg_id(gpui_view, sel(b"superview\0"));
                if superview.is_null() {
                    return Err("GPUI NSView has no superview yet".to_string());
                }
                let ns_view_cls = objc_getClass(b"NSView\0".as_ptr() as *const c_char);
                if ns_view_cls.is_null() {
                    return Err("Could not resolve NSView class".to_string());
                }
                let gpui_frame = msg_frame(gpui_view, sel(b"frame\0"));
                let alloc = msg_id(ns_view_cls, sel(b"alloc\0"));
                let video_view = msg_init_with_frame(alloc, sel(b"initWithFrame:\0"), gpui_frame);
                if video_view.is_null() {
                    return Err("[[NSView alloc] initWithFrame:] returned null".to_string());
                }
                msg_set_bool(video_view, sel(b"setWantsLayer:\0"), true);
                msg_add_subview_positioned(
                    superview,
                    sel(b"addSubview:positioned:relativeTo:\0"),
                    video_view,
                    NS_WINDOW_BELOW,
                    gpui_view,
                );
                Ok(Self {
                    gpui_view,
                    superview,
                    video_view,
                    ready: AtomicBool::new(true),
                })
            }
        }

        pub fn wid(&self) -> i64 {
            self.video_view as usize as i64
        }

        pub fn is_ready(&self) -> bool {
            self.ready.load(Ordering::Acquire)
        }

        pub fn set_rect(&self, x: i32, y: i32, width: i32, height: i32, _scale: f32) {
            if width <= 0 || height <= 0 {
                return;
            }
            unsafe {
                let gpui_frame = msg_frame(self.gpui_view, sel(b"frame\0"));
                let is_flipped = msg_bool(self.superview, sel(b"isFlipped\0"));
                let fx = gpui_frame.origin.x + (x as c_double);
                let fy = if is_flipped {
                    gpui_frame.origin.y + (y as c_double)
                } else {
                    gpui_frame.origin.y + gpui_frame.size.height
                        - (y as c_double)
                        - (height as c_double)
                };
                let rect = CGRect {
                    origin: CGPoint { x: fx, y: fy },
                    size: CGSize {
                        width: width as c_double,
                        height: height as c_double,
                    },
                };
                msg_set_frame(self.video_view, sel(b"setFrame:\0"), rect);
            }
        }
    }

    impl Drop for NativeMpvSurface {
        fn drop(&mut self) {
            self.ready.store(false, Ordering::Release);
            unsafe {
                if !self.video_view.is_null() {
                    msg_void(self.video_view, sel(b"removeFromSuperview\0"));
                    msg_void(self.video_view, sel(b"release\0"));
                    self.video_view = std::ptr::null_mut();
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use std::ffi::c_void;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    type Hwnd = isize;
    type Hinstance = isize;
    type Hmenu = isize;
    type Bool = i32;

    type SubclassProc = unsafe extern "system" fn(
        hwnd: Hwnd,
        msg: u32,
        wparam: usize,
        lparam: isize,
        id_subclass: usize,
        ref_data: usize,
    ) -> isize;

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    struct Point {
        x: i32,
        y: i32,
    }

    const WS_POPUP: u32 = 0x8000_0000;
    const WS_DISABLED: u32 = 0x0800_0000;
    const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
    const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
    const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
    const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_SHOWWINDOW: u32 = 0x0040;
    const SW_HIDE: i32 = 0;

    const WM_MOVE: u32 = 0x0003;
    const WM_SIZE: u32 = 0x0005;
    const WM_ACTIVATE: u32 = 0x0006;
    const WM_SHOWWINDOW: u32 = 0x0018;
    const WM_WINDOWPOSCHANGED: u32 = 0x0047;
    const WM_NCDESTROY: u32 = 0x0082;

    const SUBCLASS_ID: usize = 0x5444_4D50; // "TDMP"

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(module_name: *const u16) -> Hinstance;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateWindowExW(
            ex_style: u32,
            class_name: *const u16,
            window_name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: Hwnd,
            menu: Hmenu,
            instance: Hinstance,
            param: *mut c_void,
        ) -> Hwnd;
        fn DestroyWindow(hwnd: Hwnd) -> Bool;
        fn SetWindowPos(
            hwnd: Hwnd,
            hwnd_insert_after: Hwnd,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> Bool;
        fn ClientToScreen(hwnd: Hwnd, point: *mut Point) -> Bool;
        fn ShowWindow(hwnd: Hwnd, cmd_show: i32) -> Bool;
        fn IsIconic(hwnd: Hwnd) -> Bool;
        fn IsWindowVisible(hwnd: Hwnd) -> Bool;
    }

    #[link(name = "comctl32")]
    unsafe extern "system" {
        fn SetWindowSubclass(
            hwnd: Hwnd,
            pfn_subclass: SubclassProc,
            id_subclass: usize,
            ref_data: usize,
        ) -> Bool;
        fn RemoveWindowSubclass(
            hwnd: Hwnd,
            pfn_subclass: SubclassProc,
            id_subclass: usize,
        ) -> Bool;
        fn DefSubclassProc(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
    }

    struct Win32SyncState {
        gpui_hwnd: Hwnd,
        video_hwnd: Hwnd,
        rect: Mutex<Option<(i32, i32, i32, i32, f32)>>,
    }

    fn sync_video_window(state: &Win32SyncState) {
        let rect = state.rect.lock().ok().and_then(|g| *g);
        let Some((x, y, width, height, scale)) = rect else {
            return;
        };
        if width <= 0 || height <= 0 {
            return;
        }
        unsafe {
            if IsIconic(state.gpui_hwnd) != 0 || IsWindowVisible(state.gpui_hwnd) == 0 {
                ShowWindow(state.video_hwnd, SW_HIDE);
                return;
            }
            let s = if scale > 0.0 { scale } else { 1.0 };
            let mut pt = Point {
                x: (x as f32 * s).round() as i32,
                y: (y as f32 * s).round() as i32,
            };
            let px_w = (width as f32 * s).round().max(1.0) as i32;
            let px_h = (height as f32 * s).round().max(1.0) as i32;
            if ClientToScreen(state.gpui_hwnd, &mut pt) != 0 {
                SetWindowPos(
                    state.video_hwnd,
                    state.gpui_hwnd,
                    pt.x,
                    pt.y,
                    px_w,
                    px_h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
    }

    unsafe extern "system" fn gpui_subclass_proc(
        hwnd: Hwnd,
        msg: u32,
        wparam: usize,
        lparam: isize,
        id_subclass: usize,
        ref_data: usize,
    ) -> isize {
        if msg == WM_NCDESTROY {
            unsafe {
                RemoveWindowSubclass(hwnd, gpui_subclass_proc, id_subclass);
                return DefSubclassProc(hwnd, msg, wparam, lparam);
            }
        }
        let res = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
        if matches!(
            msg,
            WM_WINDOWPOSCHANGED | WM_MOVE | WM_SIZE | WM_SHOWWINDOW | WM_ACTIVATE
        ) && ref_data != 0
        {
            let state = unsafe { &*(ref_data as *const Win32SyncState) };
            sync_video_window(state);
        }
        res
    }

    pub struct NativeMpvSurface {
        gpui_hwnd: Hwnd,
        video_hwnd: Hwnd,
        sync_state: *mut Win32SyncState,
        subclassed: bool,
        ready: AtomicBool,
    }

    unsafe impl Send for NativeMpvSurface {}

    impl NativeMpvSurface {
        pub fn create_windows(gpui_hwnd: isize) -> Result<Self, String> {
            if gpui_hwnd == 0 {
                return Err("Win32 HWND handle is null".to_string());
            }
            // UTF-16 "STATIC\0" built-in Win32 class requires no custom WndProc registration.
            let class_name: [u16; 7] = [
                b'S' as u16,
                b'T' as u16,
                b'A' as u16,
                b'T' as u16,
                b'I' as u16,
                b'C' as u16,
                0,
            ];
            let title: [u16; 1] = [0];
            unsafe {
                let hinst = GetModuleHandleW(std::ptr::null());
                // Unowned borderless popup so SetWindowPos can place it strictly *behind*
                // GPUI's transparent HWND (an owned window is always forced above its owner).
                let video_hwnd = CreateWindowExW(
                    WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
                    class_name.as_ptr(),
                    title.as_ptr(),
                    WS_POPUP | WS_DISABLED | WS_CLIPSIBLINGS,
                    0,
                    0,
                    1,
                    1,
                    0,
                    0,
                    hinst,
                    std::ptr::null_mut(),
                );
                if video_hwnd == 0 {
                    return Err("CreateWindowExW failed to create mpv host window".to_string());
                }
                let sync_state = Box::into_raw(Box::new(Win32SyncState {
                    gpui_hwnd,
                    video_hwnd,
                    rect: Mutex::new(None),
                }));
                let subclassed = SetWindowSubclass(
                    gpui_hwnd,
                    gpui_subclass_proc,
                    SUBCLASS_ID,
                    sync_state as usize,
                ) != 0;
                Ok(Self {
                    gpui_hwnd,
                    video_hwnd,
                    sync_state,
                    subclassed,
                    ready: AtomicBool::new(true),
                })
            }
        }

        pub fn wid(&self) -> i64 {
            self.video_hwnd as i64
        }

        pub fn is_ready(&self) -> bool {
            self.ready.load(Ordering::Acquire)
        }

        pub fn set_rect(&self, x: i32, y: i32, width: i32, height: i32, scale: f32) {
            if width <= 0 || height <= 0 || self.sync_state.is_null() {
                return;
            }
            let state = unsafe { &*self.sync_state };
            if let Ok(mut guard) = state.rect.lock() {
                *guard = Some((x, y, width, height, scale));
            }
            sync_video_window(state);
        }
    }

    impl Drop for NativeMpvSurface {
        fn drop(&mut self) {
            self.ready.store(false, Ordering::Release);
            unsafe {
                if self.subclassed && self.gpui_hwnd != 0 {
                    RemoveWindowSubclass(self.gpui_hwnd, gpui_subclass_proc, SUBCLASS_ID);
                    self.subclassed = false;
                }
                if self.video_hwnd != 0 {
                    DestroyWindow(self.video_hwnd);
                    self.video_hwnd = 0;
                }
                if !self.sync_state.is_null() {
                    let _ = Box::from_raw(self.sync_state);
                    self.sync_state = std::ptr::null_mut();
                }
            }
        }
    }
}

pub use platform::NativeMpvSurface;
