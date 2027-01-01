//! First-class `libmpv` playback & frame-rendering engine loaded dynamically via `libloading`.
//!
//! Uses `mpv_render_context` with the software (`"sw"`) backend rendering directly into a
//! BGRA pixel buffer wrapped in a GPUI `RenderImage`, so video integrates natively inside
//! GPUI's layout tree (rounded corners, Video.js v10 overlay controls, popovers, fullscreen)
//! without X11/Wayland subsurface clipping.

use std::ffi::{CStr, CString, c_char, c_double, c_int, c_void};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use gpui::RenderImage;
use image::{Frame, RgbaImage};
use libloading::{Library, Symbol};
use smallvec::smallvec;

#[cfg(target_os = "linux")]
use crate::preview::mpv_gl::{SurfaceRect, WaylandMpvGl};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::preview::mpv_native::NativeMpvSurface;

/// Platform-specific raw window handle used to host a GPU-accelerated `libmpv`
/// video layer directly behind GPUI's transparent UI surface.
#[derive(Clone, Copy, Debug)]
pub enum NativeWindowHandle {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Wayland { display: usize, surface: usize },
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    AppKit { ns_view: usize },
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    Win32 { hwnd: isize },
}

#[repr(C)]
pub(crate) struct MpvHandle {
    _private: [u8; 0],
}

#[repr(C)]
pub(crate) struct MpvRenderContext {
    _private: [u8; 0],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct MpvRenderParam {
    pub(crate) param_type: c_int,
    pub(crate) data: *mut c_void,
}

#[cfg(target_os = "linux")]
#[repr(C)]
pub(crate) struct MpvOpenGLInitParams {
    pub(crate) get_proc_address: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    pub(crate) get_proc_address_ctx: *mut c_void,
}

#[cfg(target_os = "linux")]
#[repr(C)]
pub(crate) struct MpvOpenGLFbo {
    pub(crate) fbo: c_int,
    pub(crate) w: c_int,
    pub(crate) h: c_int,
    pub(crate) internal_format: c_int,
}

const MPV_FORMAT_STRING: c_int = 1;
const MPV_FORMAT_FLAG: c_int = 3;
const MPV_FORMAT_INT64: c_int = 4;
const MPV_FORMAT_DOUBLE: c_int = 5;

pub(crate) const MPV_RENDER_PARAM_INVALID: c_int = 0;
pub(crate) const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
#[cfg(target_os = "linux")]
pub(crate) const MPV_RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
#[cfg(target_os = "linux")]
pub(crate) const MPV_RENDER_PARAM_OPENGL_FBO: c_int = 3;
#[cfg(target_os = "linux")]
pub(crate) const MPV_RENDER_PARAM_FLIP_Y: c_int = 4;
#[cfg(target_os = "linux")]
pub(crate) const MPV_RENDER_PARAM_WL_DISPLAY: c_int = 9;
const MPV_RENDER_PARAM_SW_SIZE: c_int = 17;
const MPV_RENDER_PARAM_SW_FORMAT: c_int = 18;
const MPV_RENDER_PARAM_SW_STRIDE: c_int = 19;
const MPV_RENDER_PARAM_SW_POINTER: c_int = 20;

pub(crate) const MPV_RENDER_UPDATE_FRAME: u64 = 1;

type FnMpvCreate = unsafe extern "C" fn() -> *mut MpvHandle;
type FnMpvInitialize = unsafe extern "C" fn(*mut MpvHandle) -> c_int;
type FnMpvTerminateDestroy = unsafe extern "C" fn(*mut MpvHandle);
type FnMpvSetOptionString =
    unsafe extern "C" fn(*mut MpvHandle, *const c_char, *const c_char) -> c_int;
type FnMpvCommand = unsafe extern "C" fn(*mut MpvHandle, *const *const c_char) -> c_int;
type FnMpvSetProperty =
    unsafe extern "C" fn(*mut MpvHandle, *const c_char, c_int, *mut c_void) -> c_int;
type FnMpvSetPropertyString =
    unsafe extern "C" fn(*mut MpvHandle, *const c_char, *const c_char) -> c_int;
type FnMpvGetProperty =
    unsafe extern "C" fn(*mut MpvHandle, *const c_char, c_int, *mut c_void) -> c_int;
type FnMpvGetPropertyString = unsafe extern "C" fn(*mut MpvHandle, *const c_char) -> *mut c_char;
type FnMpvFree = unsafe extern "C" fn(*mut c_void);
type FnMpvErrorString = unsafe extern "C" fn(c_int) -> *const c_char;

pub(crate) type FnMpvRenderContextCreate = unsafe extern "C" fn(
    *mut *mut MpvRenderContext,
    *mut MpvHandle,
    *mut MpvRenderParam,
) -> c_int;
pub(crate) type FnMpvRenderContextSetUpdateCb = unsafe extern "C" fn(
    *mut MpvRenderContext,
    Option<unsafe extern "C" fn(*mut c_void)>,
    *mut c_void,
);
pub(crate) type FnMpvRenderContextUpdate = unsafe extern "C" fn(*mut MpvRenderContext) -> u64;
pub(crate) type FnMpvRenderContextRender =
    unsafe extern "C" fn(*mut MpvRenderContext, *mut MpvRenderParam) -> c_int;
pub(crate) type FnMpvRenderContextFree = unsafe extern "C" fn(*mut MpvRenderContext);

pub(crate) struct MpvVtable {
    _lib: Library,
    create: FnMpvCreate,
    initialize: FnMpvInitialize,
    terminate_destroy: FnMpvTerminateDestroy,
    set_option_string: FnMpvSetOptionString,
    command: FnMpvCommand,
    set_property: FnMpvSetProperty,
    set_property_string: FnMpvSetPropertyString,
    get_property: FnMpvGetProperty,
    get_property_string: FnMpvGetPropertyString,
    free: FnMpvFree,
    error_string: FnMpvErrorString,
    pub(crate) render_context_create: FnMpvRenderContextCreate,
    pub(crate) render_context_set_update_cb: FnMpvRenderContextSetUpdateCb,
    pub(crate) render_context_update: FnMpvRenderContextUpdate,
    pub(crate) render_context_render: FnMpvRenderContextRender,
    pub(crate) render_context_free: FnMpvRenderContextFree,
}

unsafe impl Send for MpvVtable {}
unsafe impl Sync for MpvVtable {}

impl MpvVtable {
    fn load() -> Result<Self, String> {
        let mut candidates: Vec<std::ffi::OsString> = Vec::new();

        if let Ok(explicit) = std::env::var("TELDRIVE_MPV_LIB") {
            let trimmed = explicit.trim();
            if !trimmed.is_empty() {
                candidates.push(trimmed.into());
            }
        }

        let base_names: &[&str] = if cfg!(target_os = "macos") {
            &["libmpv.2.dylib", "libmpv.dylib"]
        } else if cfg!(target_os = "windows") {
            &["libmpv-2.dll", "mpv-2.dll", "mpv-1.dll"]
        } else {
            &["libmpv.so.2", "libmpv.so", "libmpv.so.1"]
        };

        // Probe next to the executable (and ../Frameworks on macOS .app bundles) first.
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            for name in base_names {
                candidates.push(dir.join(name).into_os_string());
            }
            #[cfg(target_os = "macos")]
            {
                let frameworks = dir.join("../Frameworks");
                for name in base_names {
                    candidates.push(frameworks.join(name).into_os_string());
                }
            }
        }

        for name in base_names {
            candidates.push((*name).into());
        }

        #[cfg(target_os = "macos")]
        {
            for p in [
                "/opt/homebrew/lib/libmpv.2.dylib",
                "/opt/homebrew/lib/libmpv.dylib",
                "/usr/local/lib/libmpv.2.dylib",
                "/usr/local/lib/libmpv.dylib",
                "/opt/local/lib/libmpv.2.dylib",
            ] {
                candidates.push(p.into());
            }
        }

        let mut last_err = String::new();
        for name in &candidates {
            match unsafe { Library::new(name) } {
                Ok(lib) => return Self::from_library(lib),
                Err(err) => last_err = format!("{}: {err}", name.to_string_lossy()),
            }
        }
        let hint = if cfg!(target_os = "macos") {
            "Install mpv via Homebrew (`brew install mpv`) or set TELDRIVE_MPV_LIB."
        } else if cfg!(target_os = "windows") {
            "Place `libmpv-2.dll` next to `teldrive-gpui.exe` or in PATH (or set TELDRIVE_MPV_LIB)."
        } else {
            "Ensure mpv / libmpv.so.2 is installed (or set TELDRIVE_MPV_LIB)."
        };
        Err(format!("Could not load libmpv ({last_err}). {hint}"))
    }

    fn from_library(lib: Library) -> Result<Self, String> {
        unsafe {
            macro_rules! sym {
                ($name:literal, $ty:ty) => {{
                    let s: Symbol<'_, $ty> = lib
                        .get($name)
                        .map_err(|e| format!("missing symbol {}: {e}", String::from_utf8_lossy($name)))?;
                    *s
                }};
            }
            Ok(Self {
                create: sym!(b"mpv_create\0", FnMpvCreate),
                initialize: sym!(b"mpv_initialize\0", FnMpvInitialize),
                terminate_destroy: sym!(b"mpv_terminate_destroy\0", FnMpvTerminateDestroy),
                set_option_string: sym!(b"mpv_set_option_string\0", FnMpvSetOptionString),
                command: sym!(b"mpv_command\0", FnMpvCommand),
                set_property: sym!(b"mpv_set_property\0", FnMpvSetProperty),
                set_property_string: sym!(b"mpv_set_property_string\0", FnMpvSetPropertyString),
                get_property: sym!(b"mpv_get_property\0", FnMpvGetProperty),
                get_property_string: sym!(b"mpv_get_property_string\0", FnMpvGetPropertyString),
                free: sym!(b"mpv_free\0", FnMpvFree),
                error_string: sym!(b"mpv_error_string\0", FnMpvErrorString),
                render_context_create: sym!(b"mpv_render_context_create\0", FnMpvRenderContextCreate),
                render_context_set_update_cb: sym!(
                    b"mpv_render_context_set_update_callback\0",
                    FnMpvRenderContextSetUpdateCb
                ),
                render_context_update: sym!(b"mpv_render_context_update\0", FnMpvRenderContextUpdate),
                render_context_render: sym!(b"mpv_render_context_render\0", FnMpvRenderContextRender),
                render_context_free: sym!(b"mpv_render_context_free\0", FnMpvRenderContextFree),
                _lib: lib,
            })
        }
    }

    pub(crate) fn err_text(&self, code: c_int) -> String {
        unsafe {
            let ptr = (self.error_string)(code);
            if ptr.is_null() {
                format!("mpv error {code}")
            } else {
                CStr::from_ptr(ptr).to_string_lossy().into_owned()
            }
        }
    }
}

struct RenderWakeState {
    dirty: bool,
    shutdown: bool,
    max_dims: (u32, u32),
    video_dims: (u32, u32),
}

struct RenderWake {
    state: Mutex<RenderWakeState>,
    cv: Condvar,
}

unsafe extern "C" fn on_mpv_render_update(ctx: *mut c_void) {
    if !ctx.is_null() {
        let wake = unsafe { &*(ctx as *const RenderWake) };
        if let Ok(mut st) = wake.state.lock() {
            st.dirty = true;
            wake.cv.notify_one();
        }
    }
}

fn compute_render_dims(video_dims: (u32, u32), max_dims: (u32, u32)) -> (u32, u32) {
    let max_w = max_dims.0.clamp(320, 1920);
    let max_h = max_dims.1.clamp(180, 1080);
    let (vw, vh) = video_dims;
    if vw > 0 && vh > 0 {
        // Never upscale in CPU swscale; let GPUI's GPU sampler handle upscaling.
        let scale = (max_w as f64 / vw as f64)
            .min(max_h as f64 / vh as f64)
            .min(1.0);
        let w = (((vw as f64 * scale).round() as u32).clamp(64, max_w) & !3).max(64);
        let h = (((vh as f64 * scale).round() as u32).clamp(64, max_h) & !1).max(64);
        (w, h)
    } else {
        ((max_w & !3).max(320), (max_h & !1).max(180))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaTrack {
    pub id: i64,
    pub label: String,
    pub lang: Option<String>,
    pub selected: bool,
}

#[derive(Clone, Debug, Default)]
pub struct CaptionStyleConfig {
    pub font_family: String,
    pub font_size: String,
    pub edge_style: String,
    pub font_scale: f64,
    pub text_opacity: f64,
    pub bg_opacity: f64,
    pub text_color: String,
    pub bg_color: String,
    pub edge_color: String,
    pub delay_secs: f64,
    pub pos_percent: i64,
}

#[derive(Clone, Debug)]
pub struct MpvSnapshot {
    pub time_pos: f64,
    pub duration: f64,
    pub buffered_end: f64,
    pub paused: bool,
    pub buffering: bool,
    pub ended: bool,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub looping: bool,
    pub video_width: u32,
    pub video_height: u32,
    pub audio_tracks: Vec<MediaTrack>,
    pub subtitle_tracks: Vec<MediaTrack>,
    pub active_aid: Option<i64>,
    pub active_sid: Option<i64>,
}

impl Default for MpvSnapshot {
    fn default() -> Self {
        Self {
            time_pos: 0.0,
            duration: 0.0,
            buffered_end: 0.0,
            paused: false,
            buffering: true,
            ended: false,
            volume: 100.0,
            muted: false,
            speed: 1.0,
            looping: false,
            video_width: 0,
            video_height: 0,
            audio_tracks: Vec::new(),
            subtitle_tracks: Vec::new(),
            active_aid: None,
            active_sid: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AspectRatioPreset {
    #[default]
    Default,
    Fill,
    Stretch,
    Ratio16_9,
    Ratio16_10,
    Ratio4_3,
    Ratio21_9,
    Ratio239_1,
    Ratio1_1,
}

impl AspectRatioPreset {
    pub const ALL: &'static [Self] = &[
        Self::Default,
        Self::Fill,
        Self::Stretch,
        Self::Ratio16_9,
        Self::Ratio16_10,
        Self::Ratio4_3,
        Self::Ratio21_9,
        Self::Ratio239_1,
        Self::Ratio1_1,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Fill => "Fill (Crop)",
            Self::Stretch => "Stretch",
            Self::Ratio16_9 => "16:9",
            Self::Ratio16_10 => "16:10",
            Self::Ratio4_3 => "4:3",
            Self::Ratio21_9 => "21:9",
            Self::Ratio239_1 => "2.39:1",
            Self::Ratio1_1 => "1:1",
        }
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&p| p == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }
}

pub struct MpvEngine {
    vt: Arc<MpvVtable>,
    handle: *mut MpvHandle,
    render_ctx: *mut MpvRenderContext,
    #[cfg(target_os = "linux")]
    gl_subsurface: Option<WaylandMpvGl>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    native_surface: Option<NativeMpvSurface>,
    wake: Arc<RenderWake>,
    latest_frame: Arc<Mutex<Option<Arc<RenderImage>>>>,
    frame_seq: Arc<AtomicU64>,
    presented_seq: u64,
    render_thread: Option<JoinHandle<()>>,
    audio_only: bool,
    last_frame: Option<Arc<RenderImage>>,
    // Track list cache to avoid per-tick FFI enumeration overhead.
    tracks_dirty: AtomicBool,
    cached_track_count: i64,
    cached_audio_tracks: Vec<MediaTrack>,
    cached_subtitle_tracks: Vec<MediaTrack>,
    cached_active_aid: Option<i64>,
    cached_active_sid: Option<i64>,
    last_tracks_poll: Option<Instant>,
}

// `MpvEngine` is owned by `TeldriveApp` on the GPUI main thread.
unsafe impl Send for MpvEngine {}

impl MpvEngine {
    pub fn new(
        audio_only: bool,
        cookie_header: Option<&str>,
        native_window: Option<NativeWindowHandle>,
    ) -> Result<Self, String> {
        let vt = Arc::new(MpvVtable::load()?);
        let handle = unsafe { (vt.create)() };
        if handle.is_null() {
            return Err("mpv_create() returned null".to_string());
        }

        let set_opt = |k: &str, v: &str| {
            if let (Ok(ck), Ok(cv)) = (CString::new(k), CString::new(v)) {
                unsafe {
                    (vt.set_option_string)(handle, ck.as_ptr(), cv.as_ptr());
                }
            }
        };

        // On macOS/Windows, create a native video host surface (NSView / HWND) behind
        // GPUI's transparent window and let libmpv drive Metal/D3D11/Vulkan via `wid`.
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let native_surface: Option<NativeMpvSurface> = if !audio_only {
            match native_window {
                #[cfg(target_os = "macos")]
                Some(NativeWindowHandle::AppKit { ns_view }) => {
                    match NativeMpvSurface::create_macos(ns_view) {
                        Ok(s) => Some(s),
                        Err(err) => {
                            eprintln!("macOS native mpv surface unavailable, falling back to sw: {err}");
                            None
                        }
                    }
                }
                #[cfg(target_os = "windows")]
                Some(NativeWindowHandle::Win32 { hwnd }) => {
                    match NativeMpvSurface::create_windows(hwnd) {
                        Ok(s) => Some(s),
                        Err(err) => {
                            eprintln!("Windows native mpv surface unavailable, falling back to sw: {err}");
                            None
                        }
                    }
                }
                _ => None,
            }
        } else {
            None
        };

        let want_native_wid = {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            {
                native_surface.is_some()
            }
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            {
                false
            }
        };

        let want_gl = cfg!(target_os = "linux")
            && !audio_only
            && matches!(native_window, Some(NativeWindowHandle::Wayland { .. }));

        let want_gpu = want_gl || want_native_wid;

        if audio_only {
            set_opt("vo", "null");
            set_opt("vid", "no");
        } else if want_native_wid {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            if let Some(ref surface) = native_surface {
                set_opt("wid", &surface.wid().to_string());
            }
            set_opt("vo", "gpu-next,gpu");
            set_opt("hwdec", "auto");
            set_opt("vd-lavc-threads", "0");
            set_opt("fbo-format", "rgba16f");
            set_opt("dither-depth", "auto");
            set_opt("target-prim", "bt.709");
            set_opt("target-trc", "srgb");
            set_opt("tone-mapping", "bt.2390");
            set_opt("hdr-compute-peak", "yes");
            set_opt("blend-subtitles", "no");
            set_opt("sub-scale-with-window", "yes");
            set_opt("sub-scale-by-window", "yes");
            set_opt("sub-use-margins", "no");
            set_opt("sub-ass-force-margins", "no");
            set_opt("sub-margin-y", "24");
            set_opt("framedrop", "vo");
            set_opt("keep-open", "yes");
        } else {
            set_opt("vo", "libmpv");
            // Try zero-copy GPU hwdec first, falling back to v4l2m2m-copy (e.g. Qualcomm Iris).
            set_opt("hwdec", "auto,v4l2m2m-copy");
            set_opt("vd-lavc-threads", "0");
            if want_gpu {
                // Full mpv GPU shader quality: 16-bit float pipeline, accurate sRGB output
                // matching desktop displays/browsers, BT.2390 HDR tone-mapping with dynamic peak,
                // proper 10-bit -> 8-bit dithering, and crisp native-res subtitles.
                set_opt("fbo-format", "rgba16f");
                set_opt("dither-depth", "auto");
                set_opt("target-prim", "bt.709");
                set_opt("target-trc", "srgb");
                set_opt("tone-mapping", "bt.2390");
                set_opt("hdr-compute-peak", "yes");
                set_opt("blend-subtitles", "no");
                set_opt("sub-scale-with-window", "yes");
                set_opt("sub-scale-by-window", "yes");
                set_opt("sub-use-margins", "no");
                set_opt("sub-ass-force-margins", "no");
                set_opt("sub-margin-y", "24");
            } else {
                set_opt("sws-scaler", "fast-bilinear");
                set_opt("sws-fast", "yes");
                set_opt("dither", "no");
            }
            set_opt("framedrop", "vo");
            set_opt("keep-open", "yes");
        }
        set_opt("osd-level", "0");
        set_opt("input-default-bindings", "no");
        set_opt("input-vo-keyboard", "no");
        set_opt("terminal", "no");
        set_opt("cache", "yes");
        set_opt("demuxer-max-bytes", "64MiB");
        set_opt("demuxer-readahead-secs", "20");
        set_opt("user-agent", "teldrive-gpui/0.1");

        if let Some(cookie) = cookie_header
            && !cookie.trim().is_empty()
        {
            set_opt("http-header-fields", &format!("Cookie: {cookie}"));
        }

        let init_rc = unsafe { (vt.initialize)(handle) };
        if init_rc < 0 {
            let msg = vt.err_text(init_rc);
            unsafe { (vt.terminate_destroy)(handle) };
            return Err(format!("mpv_initialize failed: {msg}"));
        }

        let wake = Arc::new(RenderWake {
            state: Mutex::new(RenderWakeState {
                dirty: false,
                shutdown: false,
                max_dims: (1280, 720),
                video_dims: (0, 0),
            }),
            cv: Condvar::new(),
        });
        let latest_frame: Arc<Mutex<Option<Arc<RenderImage>>>> = Arc::new(Mutex::new(None));
        let frame_seq = Arc::new(AtomicU64::new(0));
        let mut render_ctx: *mut MpvRenderContext = std::ptr::null_mut();
        let mut render_thread: Option<JoinHandle<()>> = None;

        #[cfg(target_os = "linux")]
        let mut gl_subsurface: Option<WaylandMpvGl> = None;

        #[cfg(target_os = "linux")]
        if !audio_only
            && let Some(NativeWindowHandle::Wayland {
                display: wl_dpy,
                surface: wl_surf,
            }) = native_window
        {
            match WaylandMpvGl::start(
                Arc::clone(&vt),
                handle,
                wl_dpy as *mut c_void,
                wl_surf as *mut c_void,
                SurfaceRect::default(),
            ) {
                Ok(gl) => {
                    gl_subsurface = Some(gl);
                }
                Err(err) => {
                    eprintln!("Wayland EGL mpv subsurface unavailable, falling back to sw: {err}");
                }
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = native_window;

        let need_sw = !audio_only && !want_native_wid && {
            #[cfg(target_os = "linux")]
            {
                gl_subsurface.is_none()
            }
            #[cfg(not(target_os = "linux"))]
            {
                true
            }
        };

        if need_sw {
            let api_sw = CString::new("sw").unwrap();
            let mut params = [
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_API_TYPE,
                    data: api_sw.as_ptr() as *mut c_void,
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_INVALID,
                    data: std::ptr::null_mut(),
                },
            ];
            let rc = unsafe {
                (vt.render_context_create)(&mut render_ctx, handle, params.as_mut_ptr())
            };
            if rc < 0 {
                let msg = vt.err_text(rc);
                unsafe { (vt.terminate_destroy)(handle) };
                return Err(format!("mpv_render_context_create(sw) failed: {msg}"));
            }
            unsafe {
                (vt.render_context_set_update_cb)(
                    render_ctx,
                    Some(on_mpv_render_update),
                    Arc::as_ptr(&wake) as *mut c_void,
                );
            }

            let vt_bg = Arc::clone(&vt);
            let wake_bg = Arc::clone(&wake);
            let latest_bg = Arc::clone(&latest_frame);
            let seq_bg = Arc::clone(&frame_seq);
            let ctx_addr = render_ctx as usize;

            if let Ok(handle_bg) = thread::Builder::new()
                .name("teldrive-mpv-render".to_string())
                .spawn(move || {
                    let fmt_bgra = CString::new("bgra").unwrap();
                    let render_ctx = ctx_addr as *mut MpvRenderContext;
                    loop {
                        let (max_dims, video_dims) = {
                            let mut st = match wake_bg.state.lock() {
                                Ok(g) => g,
                                Err(_) => break,
                            };
                            while !st.dirty && !st.shutdown {
                                match wake_bg.cv.wait_timeout(st, Duration::from_millis(100)) {
                                    Ok((guard, _)) => st = guard,
                                    Err(_) => return,
                                }
                            }
                            if st.shutdown {
                                break;
                            }
                            st.dirty = false;
                            (st.max_dims, st.video_dims)
                        };

                        let flags = unsafe { (vt_bg.render_context_update)(render_ctx) };
                        if (flags & MPV_RENDER_UPDATE_FRAME) == 0 {
                            continue;
                        }

                        let (w, h) = compute_render_dims(video_dims, max_dims);
                        let mut dims: [c_int; 2] = [w as c_int, h as c_int];
                        let mut stride: usize = (w as usize) * 4;
                        let mut buf: Vec<u8> = vec![0u8; stride * (h as usize)];

                        let mut params = [
                            MpvRenderParam {
                                param_type: MPV_RENDER_PARAM_SW_SIZE,
                                data: dims.as_mut_ptr() as *mut c_void,
                            },
                            MpvRenderParam {
                                param_type: MPV_RENDER_PARAM_SW_FORMAT,
                                data: fmt_bgra.as_ptr() as *mut c_void,
                            },
                            MpvRenderParam {
                                param_type: MPV_RENDER_PARAM_SW_STRIDE,
                                data: (&mut stride as *mut usize) as *mut c_void,
                            },
                            MpvRenderParam {
                                param_type: MPV_RENDER_PARAM_SW_POINTER,
                                data: buf.as_mut_ptr() as *mut c_void,
                            },
                            MpvRenderParam {
                                param_type: MPV_RENDER_PARAM_INVALID,
                                data: std::ptr::null_mut(),
                            },
                        ];

                        let rc =
                            unsafe { (vt_bg.render_context_render)(render_ctx, params.as_mut_ptr()) };
                        if rc < 0 {
                            continue;
                        }

                        if let Some(img) = RgbaImage::from_raw(w, h, buf) {
                            let render_img =
                                Arc::new(RenderImage::new(smallvec![Frame::new(img)]));
                            if let Ok(mut slot) = latest_bg.lock() {
                                *slot = Some(render_img);
                            }
                            seq_bg.fetch_add(1, Ordering::Release);
                        }
                    }
                })
            {
                render_thread = Some(handle_bg);
            }
        }

        Ok(Self {
            vt,
            handle,
            render_ctx,
            #[cfg(target_os = "linux")]
            gl_subsurface,
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            native_surface,
            wake,
            latest_frame,
            frame_seq,
            presented_seq: 0,
            render_thread,
            audio_only,
            last_frame: None,
            tracks_dirty: AtomicBool::new(true),
            cached_track_count: -1,
            cached_audio_tracks: Vec::new(),
            cached_subtitle_tracks: Vec::new(),
            cached_active_aid: None,
            cached_active_sid: None,
            last_tracks_poll: None,
        })
    }

    pub fn load_url(&mut self, url: &str) -> Result<(), String> {
        self.last_frame = None;
        self.tracks_dirty.store(true, Ordering::Release);
        self.cached_track_count = -1;
        self.command(&["loadfile", url, "replace"])
    }

    pub fn command(&self, args: &[&str]) -> Result<(), String> {
        let cstrings: Vec<CString> = args
            .iter()
            .map(|a| CString::new(*a).map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        let mut ptrs: Vec<*const c_char> = cstrings.iter().map(|s| s.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        let rc = unsafe { (self.vt.command)(self.handle, ptrs.as_ptr()) };
        if rc < 0 {
            Err(self.vt.err_text(rc))
        } else {
            Ok(())
        }
    }

    pub fn set_property_str(&self, name: &str, value: &str) {
        if let (Ok(cn), Ok(cv)) = (CString::new(name), CString::new(value)) {
            unsafe {
                (self.vt.set_property_string)(self.handle, cn.as_ptr(), cv.as_ptr());
            }
        }
    }

    pub fn set_property_f64(&self, name: &str, mut value: f64) {
        if let Ok(cn) = CString::new(name) {
            unsafe {
                (self.vt.set_property)(
                    self.handle,
                    cn.as_ptr(),
                    MPV_FORMAT_DOUBLE,
                    (&mut value as *mut f64) as *mut c_void,
                );
            }
        }
    }

    pub fn set_property_i64(&self, name: &str, mut value: i64) {
        if let Ok(cn) = CString::new(name) {
            unsafe {
                (self.vt.set_property)(
                    self.handle,
                    cn.as_ptr(),
                    MPV_FORMAT_INT64,
                    (&mut value as *mut i64) as *mut c_void,
                );
            }
        }
    }

    pub fn set_property_flag(&self, name: &str, value: bool) {
        let mut flag: c_int = if value { 1 } else { 0 };
        if let Ok(cn) = CString::new(name) {
            unsafe {
                (self.vt.set_property)(
                    self.handle,
                    cn.as_ptr(),
                    MPV_FORMAT_FLAG,
                    (&mut flag as *mut c_int) as *mut c_void,
                );
            }
        }
    }

    fn get_property_f64(&self, name: &str) -> Option<f64> {
        let cn = CString::new(name).ok()?;
        let mut out: c_double = 0.0;
        let rc = unsafe {
            (self.vt.get_property)(
                self.handle,
                cn.as_ptr(),
                MPV_FORMAT_DOUBLE,
                (&mut out as *mut c_double) as *mut c_void,
            )
        };
        if rc >= 0 && out.is_finite() {
            Some(out)
        } else {
            None
        }
    }

    fn get_property_i64(&self, name: &str) -> Option<i64> {
        let cn = CString::new(name).ok()?;
        let mut out: i64 = 0;
        let rc = unsafe {
            (self.vt.get_property)(
                self.handle,
                cn.as_ptr(),
                MPV_FORMAT_INT64,
                (&mut out as *mut i64) as *mut c_void,
            )
        };
        if rc >= 0 { Some(out) } else { None }
    }

    fn get_property_flag(&self, name: &str) -> Option<bool> {
        let cn = CString::new(name).ok()?;
        let mut out: c_int = 0;
        let rc = unsafe {
            (self.vt.get_property)(
                self.handle,
                cn.as_ptr(),
                MPV_FORMAT_FLAG,
                (&mut out as *mut c_int) as *mut c_void,
            )
        };
        if rc >= 0 { Some(out != 0) } else { None }
    }

    fn get_property_string(&self, name: &str) -> Option<String> {
        let cn = CString::new(name).ok()?;
        let ptr = unsafe { (self.vt.get_property_string)(self.handle, cn.as_ptr()) };
        if ptr.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() };
        unsafe { (self.vt.free)(ptr as *mut c_void) };
        Some(s)
    }

    pub fn set_paused(&self, paused: bool) {
        self.set_property_flag("pause", paused);
    }

    pub fn toggle_pause(&self) {
        let paused = self.get_property_flag("pause").unwrap_or(false);
        self.set_paused(!paused);
    }

    pub fn seek_relative(&self, seconds: f64) {
        let s = format!("{seconds:.2}");
        let _ = self.command(&["seek", &s, "relative"]);
    }

    pub fn seek_absolute(&self, seconds: f64) {
        let s = format!("{:.2}", seconds.max(0.0));
        let _ = self.command(&["seek", &s, "absolute"]);
    }

    pub fn set_volume(&self, volume: f64) {
        self.set_property_f64("volume", volume.clamp(0.0, 100.0));
    }

    pub fn set_muted(&self, muted: bool) {
        self.set_property_flag("mute", muted);
    }

    pub fn set_speed(&self, speed: f64) {
        self.set_property_f64("speed", speed.clamp(0.25, 4.0));
    }

    pub fn set_loop(&self, looping: bool) {
        self.set_property_str("loop-file", if looping { "inf" } else { "no" });
    }

    pub fn set_audio_track(&self, aid: i64) {
        self.set_property_i64("aid", aid);
        self.tracks_dirty.store(true, Ordering::Release);
    }

    pub fn set_subtitle_track(&self, sid: Option<i64>) {
        match sid {
            Some(id) => self.set_property_i64("sid", id),
            None => self.set_property_str("sid", "no"),
        }
        self.tracks_dirty.store(true, Ordering::Release);
    }

    pub fn apply_caption_style(&self, cfg: &CaptionStyleConfig) {
        let font = match cfg.font_family.as_str() {
            "serif" => "Georgia",
            "monospace" => "DejaVu Sans Mono",
            _ => "Geist",
        };
        self.set_property_str("sub-font", font);

        let base_scale = match cfg.font_size.as_str() {
            "small" => 0.8,
            "large" => 1.3,
            _ => 1.0,
        };
        let scale = (base_scale * (cfg.font_scale / 100.0)).clamp(0.4, 3.0);
        self.set_property_f64("sub-scale", scale);

        self.set_property_str(
            "sub-color",
            &hex_with_alpha(&cfg.text_color, cfg.text_opacity),
        );
        self.set_property_str(
            "sub-back-color",
            &hex_with_alpha(&cfg.bg_color, cfg.bg_opacity),
        );
        self.set_property_str("sub-border-color", &hex_with_alpha(&cfg.edge_color, 1.0));

        match cfg.edge_style.as_str() {
            "none" => {
                self.set_property_f64("sub-border-size", 0.0);
                self.set_property_f64("sub-shadow-offset", 0.0);
            }
            "shadow" => {
                self.set_property_f64("sub-border-size", 2.0);
                self.set_property_f64("sub-shadow-offset", 1.5);
            }
            _ => {
                self.set_property_f64("sub-border-size", 2.5);
                self.set_property_f64("sub-shadow-offset", 0.0);
            }
        }
        self.set_property_f64("sub-delay", cfg.delay_secs);
        self.set_property_i64("sub-pos", (96 - cfg.pos_percent).clamp(10, 100));
    }

    pub fn set_aspect_ratio(&self, preset: AspectRatioPreset) {
        let (aspect, panscan, keepaspect, use_margins, ass_video_data) = match preset {
            AspectRatioPreset::Default => ("-1", 0.0, "yes", "no", "all"),
            // Fill crops video edges via panscan, so anchor subs to the visible viewport
            // instead of letting them get cropped off-screen.
            AspectRatioPreset::Fill => ("-1", 1.0, "yes", "yes", "all"),
            AspectRatioPreset::Stretch => ("-1", 0.0, "no", "no", "none"),
            AspectRatioPreset::Ratio16_9 => ("16:9", 0.0, "yes", "no", "none"),
            AspectRatioPreset::Ratio16_10 => ("16:10", 0.0, "yes", "no", "none"),
            AspectRatioPreset::Ratio4_3 => ("4:3", 0.0, "yes", "no", "none"),
            AspectRatioPreset::Ratio21_9 => ("21:9", 0.0, "yes", "no", "none"),
            AspectRatioPreset::Ratio239_1 => ("2.39:1", 0.0, "yes", "no", "none"),
            AspectRatioPreset::Ratio1_1 => ("1:1", 0.0, "yes", "no", "none"),
        };
        self.set_property_str("video-aspect-override", aspect);
        self.set_property_f64("panscan", panscan);
        self.set_property_str("keepaspect", keepaspect);
        // Auto-position subtitles inside the active video frame rect (except Fill/Crop
        // where the video extends past the viewport), and prevent ASS stretching.
        self.set_property_str("sub-use-margins", use_margins);
        self.set_property_str("sub-ass-force-margins", use_margins);
        self.set_property_str("sub-ass-use-video-data", ass_video_data);
    }

    pub fn poll_snapshot(&mut self) -> MpvSnapshot {
        let time_pos = self.get_property_f64("time-pos").unwrap_or(0.0).max(0.0);
        let duration = self.get_property_f64("duration").unwrap_or(0.0).max(0.0);
        let buffered_end = self
            .get_property_f64("demuxer-cache-time")
            .unwrap_or(time_pos)
            .min(duration.max(time_pos));
        let paused = self.get_property_flag("pause").unwrap_or(false);
        let buffering = self.get_property_flag("paused-for-cache").unwrap_or(false)
            || (duration <= 0.0 && !paused);
        let ended = self.get_property_flag("eof-reached").unwrap_or(false);
        let volume = self.get_property_f64("volume").unwrap_or(100.0);
        let muted = self.get_property_flag("mute").unwrap_or(false);
        let speed = self.get_property_f64("speed").unwrap_or(1.0);
        let looping = self
            .get_property_string("loop-file")
            .map(|v| v == "inf" || v == "yes")
            .unwrap_or(false);
        let video_width = self.get_property_i64("video-params/w").unwrap_or(0).max(0) as u32;
        let video_height = self.get_property_i64("video-params/h").unwrap_or(0).max(0) as u32;

        if video_width > 0 && video_height > 0 {
            if let Ok(mut st) = self.wake.state.lock() {
                if st.video_dims != (video_width, video_height) {
                    st.video_dims = (video_width, video_height);
                    st.dirty = true;
                    self.wake.cv.notify_one();
                    let hwdec = self
                        .get_property_string("hwdec-current")
                        .unwrap_or_else(|| "none".to_string());
                    let pixfmt = self
                        .get_property_string("video-params/pixelformat")
                        .unwrap_or_else(|| "?".to_string());
                    let matrix = self
                        .get_property_string("video-params/colormatrix")
                        .unwrap_or_else(|| "?".to_string());
                    let prim = self
                        .get_property_string("video-params/primaries")
                        .unwrap_or_else(|| "?".to_string());
                    let gamma = self
                        .get_property_string("video-params/gamma")
                        .unwrap_or_else(|| "?".to_string());
                    let levels = self
                        .get_property_string("video-params/colorlevels")
                        .unwrap_or_else(|| "?".to_string());
                    let out_gamma = self
                        .get_property_string("video-out-params/gamma")
                        .unwrap_or_else(|| "?".to_string());
                    let out_levels = self
                        .get_property_string("video-out-params/colorlevels")
                        .unwrap_or_else(|| "?".to_string());
                    eprintln!(
                        "[mpv] {video_width}x{video_height} hwdec={hwdec} pixfmt={pixfmt} in=({matrix}/{prim}/{gamma}/{levels}) out=(gamma={out_gamma}/levels={out_levels})"
                    );
                }
            }
        }

        let track_count = self.get_property_i64("track-list/count").unwrap_or(0).clamp(0, 64);
        let need_tracks = self.tracks_dirty.swap(false, Ordering::AcqRel)
            || track_count != self.cached_track_count
            || self
                .last_tracks_poll
                .map(|t| t.elapsed() >= Duration::from_secs(2))
                .unwrap_or(true);

        if need_tracks {
            let mut audio_tracks = Vec::new();
            let mut subtitle_tracks = Vec::new();
            let mut active_aid = None;
            let mut active_sid = None;

            for idx in 0..track_count {
                let Some(kind) = self.get_property_string(&format!("track-list/{idx}/type")) else {
                    continue;
                };
                let id = self.get_property_i64(&format!("track-list/{idx}/id")).unwrap_or(idx + 1);
                let title = self.get_property_string(&format!("track-list/{idx}/title"));
                let lang = self.get_property_string(&format!("track-list/{idx}/lang"));
                let selected = self
                    .get_property_flag(&format!("track-list/{idx}/selected"))
                    .unwrap_or(false);
                let label = match (title.filter(|s| !s.is_empty()), lang.clone().filter(|s| !s.is_empty())) {
                    (Some(t), Some(l)) => format!("{t} ({})", l.to_uppercase()),
                    (Some(t), None) => t,
                    (None, Some(l)) => format!("Track {id} ({})", l.to_uppercase()),
                    (None, None) => format!("Track {id}"),
                };
                let track = MediaTrack {
                    id,
                    label,
                    lang,
                    selected,
                };
                if kind == "audio" {
                    if selected {
                        active_aid = Some(id);
                    }
                    audio_tracks.push(track);
                } else if kind == "sub" {
                    if selected {
                        active_sid = Some(id);
                    }
                    subtitle_tracks.push(track);
                }
            }

            self.cached_track_count = track_count;
            self.cached_audio_tracks = audio_tracks;
            self.cached_subtitle_tracks = subtitle_tracks;
            self.cached_active_aid = active_aid;
            self.cached_active_sid = active_sid;
            self.last_tracks_poll = Some(Instant::now());
        }

        MpvSnapshot {
            time_pos,
            duration,
            buffered_end,
            paused,
            buffering,
            ended,
            volume,
            muted,
            speed,
            looping,
            video_width,
            video_height,
            audio_tracks: self.cached_audio_tracks.clone(),
            subtitle_tracks: self.cached_subtitle_tracks.clone(),
            active_aid: self.cached_active_aid,
            active_sid: self.cached_active_sid,
        }
    }

    /// Consume the latest background-rendered video frame (non-blocking).
    /// Returns `(has_new_frame, evicted_previous_frame)` so the caller can drop the
    /// evicted texture from GPUI's GPU sprite atlas immediately.
    pub fn consume_ready_frame(
        &mut self,
        target_w: u32,
        target_h: u32,
    ) -> (bool, Option<Arc<RenderImage>>) {
        if self.audio_only || self.render_ctx.is_null() {
            return (false, None);
        }

        let max_dims = (target_w.clamp(320, 1920), target_h.clamp(180, 1080));
        if let Ok(mut st) = self.wake.state.lock() {
            if st.max_dims != max_dims {
                st.max_dims = max_dims;
                st.dirty = true;
                self.wake.cv.notify_one();
            }
        }

        let seq = self.frame_seq.load(Ordering::Acquire);
        if seq == self.presented_seq {
            return (false, None);
        }

        let next = self
            .latest_frame
            .lock()
            .ok()
            .and_then(|mut slot| slot.take());

        if let Some(render_img) = next {
            self.presented_seq = seq;
            let evicted = self.last_frame.replace(render_img);
            (true, evicted)
        } else {
            (false, None)
        }
    }

    pub fn uses_gpu_subsurface(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.gl_subsurface.is_some()
        }
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.native_surface.is_some()
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            false
        }
    }

    pub fn is_gpu_surface_ready(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.gl_subsurface.as_ref().is_some_and(|g| g.is_ready())
        }
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.native_surface.as_ref().is_some_and(|s| s.is_ready())
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            false
        }
    }

    pub fn set_surface_rect(&self, x: i32, y: i32, width: i32, height: i32, scale: f32) {
        #[cfg(target_os = "linux")]
        if let Some(ref gl) = self.gl_subsurface {
            gl.set_rect(SurfaceRect {
                x,
                y,
                width,
                height,
                scale,
            });
        }
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Some(ref surface) = self.native_surface {
            surface.set_rect(x, y, width, height, scale);
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        let _ = (x, y, width, height, scale);
    }

    pub fn take_last_frame(&mut self) -> Option<Arc<RenderImage>> {
        self.last_frame.take()
    }

    pub fn current_frame(&self) -> Option<Arc<RenderImage>> {
        self.last_frame.clone()
    }
}

impl Drop for MpvEngine {
    fn drop(&mut self) {
        // Destroy Linux GL subsurface & its mpv render context BEFORE terminating mpv handle.
        #[cfg(target_os = "linux")]
        {
            self.gl_subsurface.take();
        }
        if let Ok(mut st) = self.wake.state.lock() {
            st.shutdown = true;
            self.wake.cv.notify_all();
        }
        if let Some(handle) = self.render_thread.take() {
            let _ = handle.join();
        }
        unsafe {
            if !self.render_ctx.is_null() {
                (self.vt.render_context_set_update_cb)(
                    self.render_ctx,
                    None,
                    std::ptr::null_mut(),
                );
                (self.vt.render_context_free)(self.render_ctx);
                self.render_ctx = std::ptr::null_mut();
            }
            if !self.handle.is_null() {
                (self.vt.terminate_destroy)(self.handle);
                self.handle = std::ptr::null_mut();
            }
        }
        // On macOS/Windows `wid` mode, tear down the native NSView/HWND AFTER mpv_terminate_destroy
        // so mpv cleanly detaches its Metal/D3D11/Vulkan swapchain first.
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.native_surface.take();
        }
    }
}

fn hex_with_alpha(hex: &str, opacity: f64) -> String {
    let clean = hex.trim().trim_start_matches('#');
    let norm = if opacity > 1.0 {
        (opacity / 100.0).clamp(0.0, 1.0)
    } else {
        opacity.clamp(0.0, 1.0)
    };
    let alpha = (norm * 255.0).round() as u8;
    if clean.len() == 6 {
        format!("#{alpha:02X}{clean}")
    } else {
        format!("#{alpha:02X}FFFFFF")
    }
}

#[allow(dead_code)]
const _MPV_FMT_STR_USED: c_int = MPV_FORMAT_STRING;
