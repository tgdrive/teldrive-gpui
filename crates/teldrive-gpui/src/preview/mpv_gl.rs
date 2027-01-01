//! Native Linux Wayland EGL subsurface + `libmpv` OpenGL (`"opengl"`) GPU renderer.
//!
//! Creates a desynchronized `wl_subsurface` placed directly below GPUI's Wayland surface,
//! attaches an EGL/GLES3 `wl_egl_window` at full physical display resolution (via `wp_viewporter`),
//! and lets `libmpv` render directly on the GPU via `MPV_RENDER_API_TYPE_OPENGL`.
//!
//! Benefits over `"sw"` software rendering:
//! - Zero CPU colorspace conversion (`libswscale` eliminated completely)
//! - Zero CPU scaling and zero GPUI `RenderImage` texture uploads
//! - Full `mpv` GPU color management, tone-mapping, and crisp native-resolution `libass` subtitles
//! - Independent frame pacing via `wl_subsurface_set_desync` (0 GPUI main-thread wakeups per frame)

#![cfg(target_os = "linux")]

use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use libloading::{Library, Symbol};
use wayland_backend::sys::client::{Backend, ObjectId};
use wayland_client::protocol::{
    wl_compositor::WlCompositor, wl_region::WlRegion, wl_registry::WlRegistry,
    wl_subcompositor::WlSubcompositor, wl_subsurface::WlSubsurface, wl_surface::WlSurface,
};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, delegate_noop};
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};

use crate::preview::mpv::{
    MPV_RENDER_PARAM_API_TYPE, MPV_RENDER_PARAM_FLIP_Y, MPV_RENDER_PARAM_INVALID,
    MPV_RENDER_PARAM_OPENGL_FBO, MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, MPV_RENDER_PARAM_WL_DISPLAY,
    MPV_RENDER_UPDATE_FRAME, MpvHandle, MpvOpenGLFbo, MpvOpenGLInitParams, MpvRenderContext,
    MpvRenderParam, MpvVtable,
};

// EGL constants
type EglDisplay = *mut c_void;
type EglConfig = *mut c_void;
type EglContext = *mut c_void;
type EglSurface = *mut c_void;
type EglBoolean = c_uint;
type EglEnum = c_uint;
type EglInt = c_int;

const EGL_TRUE: EglBoolean = 1;
const EGL_NONE: EglInt = 0x3038;
const EGL_PLATFORM_WAYLAND_KHR: EglEnum = 0x31D8;
const EGL_OPENGL_ES_API: EglEnum = 0x30A0;
const EGL_OPENGL_API: EglEnum = 0x30A2;
const EGL_SURFACE_TYPE: EglInt = 0x3033;
const EGL_WINDOW_BIT: EglInt = 0x0004;
const EGL_RENDERABLE_TYPE: EglInt = 0x3040;
const EGL_OPENGL_ES3_BIT: EglInt = 0x0040;
const EGL_OPENGL_ES2_BIT: EglInt = 0x0004;
const EGL_OPENGL_BIT: EglInt = 0x0008;
const EGL_RED_SIZE: EglInt = 0x3024;
const EGL_GREEN_SIZE: EglInt = 0x3023;
const EGL_BLUE_SIZE: EglInt = 0x3022;
const EGL_ALPHA_SIZE: EglInt = 0x3021;
const EGL_CONTEXT_MAJOR_VERSION: EglInt = 0x3098;
const EGL_CONTEXT_MINOR_VERSION: EglInt = 0x30FB;
const EGL_CONTEXT_OPENGL_PROFILE_MASK: EglInt = 0x30FD;
const EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT: EglInt = 0x00000001;

type FnEglGetDisplay = unsafe extern "C" fn(*mut c_void) -> EglDisplay;
type FnEglGetPlatformDisplay =
    unsafe extern "C" fn(EglEnum, *mut c_void, *const isize) -> EglDisplay;
type FnEglInitialize = unsafe extern "C" fn(EglDisplay, *mut EglInt, *mut EglInt) -> EglBoolean;
type FnEglBindApi = unsafe extern "C" fn(EglEnum) -> EglBoolean;
type FnEglChooseConfig = unsafe extern "C" fn(
    EglDisplay,
    *const EglInt,
    *mut EglConfig,
    EglInt,
    *mut EglInt,
) -> EglBoolean;
type FnEglCreateContext =
    unsafe extern "C" fn(EglDisplay, EglConfig, EglContext, *const EglInt) -> EglContext;
type FnEglCreateWindowSurface =
    unsafe extern "C" fn(EglDisplay, EglConfig, *mut c_void, *const EglInt) -> EglSurface;
type FnEglMakeCurrent =
    unsafe extern "C" fn(EglDisplay, EglSurface, EglSurface, EglContext) -> EglBoolean;
type FnEglSwapBuffers = unsafe extern "C" fn(EglDisplay, EglSurface) -> EglBoolean;
type FnEglSwapInterval = unsafe extern "C" fn(EglDisplay, EglInt) -> EglBoolean;
type FnEglDestroySurface = unsafe extern "C" fn(EglDisplay, EglSurface) -> EglBoolean;
type FnEglDestroyContext = unsafe extern "C" fn(EglDisplay, EglContext) -> EglBoolean;
type FnEglGetProcAddress = unsafe extern "C" fn(*const c_char) -> *mut c_void;

type FnWlEglWindowCreate = unsafe extern "C" fn(*mut c_void, c_int, c_int) -> *mut c_void;
type FnWlEglWindowResize = unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int);
type FnWlEglWindowDestroy = unsafe extern "C" fn(*mut c_void);

struct EglVtable {
    _egl_lib: Library,
    _wl_egl_lib: Library,
    get_display: FnEglGetDisplay,
    get_platform_display: Option<FnEglGetPlatformDisplay>,
    initialize: FnEglInitialize,
    bind_api: FnEglBindApi,
    choose_config: FnEglChooseConfig,
    create_context: FnEglCreateContext,
    create_window_surface: FnEglCreateWindowSurface,
    make_current: FnEglMakeCurrent,
    swap_buffers: FnEglSwapBuffers,
    swap_interval: FnEglSwapInterval,
    destroy_surface: FnEglDestroySurface,
    destroy_context: FnEglDestroyContext,
    get_proc_address: FnEglGetProcAddress,
    wl_egl_window_create: FnWlEglWindowCreate,
    wl_egl_window_resize: FnWlEglWindowResize,
    wl_egl_window_destroy: FnWlEglWindowDestroy,
}

impl EglVtable {
    fn load() -> Result<Self, String> {
        let egl_lib = ["libEGL.so.1", "libEGL.so", "libEGL_mesa.so.0"]
            .into_iter()
            .find_map(|name| unsafe { Library::new(name).ok() })
            .ok_or_else(|| "Could not load libEGL.so.1".to_string())?;

        let wl_egl_lib = ["libwayland-egl.so.1", "libwayland-egl.so"]
            .into_iter()
            .find_map(|name| unsafe { Library::new(name).ok() })
            .ok_or_else(|| "Could not load libwayland-egl.so.1".to_string())?;

        unsafe {
            macro_rules! sym {
                ($lib:expr, $name:literal, $ty:ty) => {{
                    let s: Symbol<'_, $ty> = $lib
                        .get($name)
                        .map_err(|e| format!("missing EGL symbol {}: {e}", String::from_utf8_lossy($name)))?;
                    *s
                }};
            }

            let get_platform_display = egl_lib
                .get::<FnEglGetPlatformDisplay>(b"eglGetPlatformDisplay\0")
                .ok()
                .map(|s| *s);

            Ok(Self {
                get_display: sym!(egl_lib, b"eglGetDisplay\0", FnEglGetDisplay),
                get_platform_display,
                initialize: sym!(egl_lib, b"eglInitialize\0", FnEglInitialize),
                bind_api: sym!(egl_lib, b"eglBindAPI\0", FnEglBindApi),
                choose_config: sym!(egl_lib, b"eglChooseConfig\0", FnEglChooseConfig),
                create_context: sym!(egl_lib, b"eglCreateContext\0", FnEglCreateContext),
                create_window_surface: sym!(
                    egl_lib,
                    b"eglCreateWindowSurface\0",
                    FnEglCreateWindowSurface
                ),
                make_current: sym!(egl_lib, b"eglMakeCurrent\0", FnEglMakeCurrent),
                swap_buffers: sym!(egl_lib, b"eglSwapBuffers\0", FnEglSwapBuffers),
                swap_interval: sym!(egl_lib, b"eglSwapInterval\0", FnEglSwapInterval),
                destroy_surface: sym!(egl_lib, b"eglDestroySurface\0", FnEglDestroySurface),
                destroy_context: sym!(egl_lib, b"eglDestroyContext\0", FnEglDestroyContext),
                get_proc_address: sym!(egl_lib, b"eglGetProcAddress\0", FnEglGetProcAddress),
                wl_egl_window_create: sym!(
                    wl_egl_lib,
                    b"wl_egl_window_create\0",
                    FnWlEglWindowCreate
                ),
                wl_egl_window_resize: sym!(
                    wl_egl_lib,
                    b"wl_egl_window_resize\0",
                    FnWlEglWindowResize
                ),
                wl_egl_window_destroy: sym!(
                    wl_egl_lib,
                    b"wl_egl_window_destroy\0",
                    FnWlEglWindowDestroy
                ),
                _egl_lib: egl_lib,
                _wl_egl_lib: wl_egl_lib,
            })
        }
    }
}

#[derive(Default)]
struct RegistryState {
    compositor: Option<WlCompositor>,
    subcompositor: Option<WlSubcompositor>,
    viewporter: Option<WpViewporter>,
}

impl Dispatch<WlRegistry, ()> for RegistryState {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wayland_client::protocol::wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wayland_client::protocol::wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_compositor" => {
                    state.compositor =
                        Some(registry.bind::<WlCompositor, _, _>(name, version.min(4), qh, ()));
                }
                "wl_subcompositor" => {
                    state.subcompositor =
                        Some(registry.bind::<WlSubcompositor, _, _>(name, 1, qh, ()));
                }
                "wp_viewporter" => {
                    state.viewporter =
                        Some(registry.bind::<WpViewporter, _, _>(name, 1, qh, ()));
                }
                _ => {}
            }
        }
    }
}

delegate_noop!(RegistryState: ignore WlCompositor);
delegate_noop!(RegistryState: ignore WlRegion);
delegate_noop!(RegistryState: ignore WlSubcompositor);
delegate_noop!(RegistryState: ignore WlSubsurface);
delegate_noop!(RegistryState: ignore WlSurface);
delegate_noop!(RegistryState: ignore WpViewporter);
delegate_noop!(RegistryState: ignore WpViewport);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
}

impl Default for SurfaceRect {
    fn default() -> Self {
        Self {
            x: 0,
            y: 0,
            width: 1280,
            height: 720,
            scale: 1.0,
        }
    }
}

struct GlWakeState {
    dirty: bool,
    rect_changed: bool,
    has_rect: bool,
    shutdown: bool,
    rect: SurfaceRect,
}

struct GlWake {
    state: Mutex<GlWakeState>,
    cv: Condvar,
    ready: AtomicBool,
}

unsafe extern "C" fn on_mpv_gl_update(ctx: *mut c_void) {
    if !ctx.is_null() {
        let wake = unsafe { &*(ctx as *const GlWake) };
        if let Ok(mut st) = wake.state.lock() {
            st.dirty = true;
            wake.cv.notify_one();
        }
    }
}

unsafe extern "C" fn mpv_egl_get_proc_address(
    ctx: *mut c_void,
    name: *const c_char,
) -> *mut c_void {
    if ctx.is_null() || name.is_null() {
        return std::ptr::null_mut();
    }
    let get_proc: FnEglGetProcAddress = unsafe { std::mem::transmute(ctx) };
    let ptr = unsafe { get_proc(name) };
    if !ptr.is_null() {
        return ptr;
    }
    // Check if libmpv asks for standard GLES symbols that might only be in libGLESv2
    let _ = unsafe { CStr::from_ptr(name) };
    std::ptr::null_mut()
}

pub struct WaylandMpvGl {
    wake: Arc<GlWake>,
    thread: Option<JoinHandle<()>>,
}

impl WaylandMpvGl {
    /// Start a dedicated Wayland EGL subsurface + `mpv_render_context("opengl")` thread.
    /// Blocks briefly until the EGL context and mpv render context are initialized (or returns Err).
    pub fn start(
        vt: Arc<MpvVtable>,
        mpv_handle: *mut MpvHandle,
        wl_display: *mut c_void,
        parent_wl_surface: *mut c_void,
        initial_rect: SurfaceRect,
    ) -> Result<Self, String> {
        let egl = EglVtable::load()?;
        let wake = Arc::new(GlWake {
            state: Mutex::new(GlWakeState {
                dirty: false,
                rect_changed: false,
                has_rect: false,
                shutdown: false,
                rect: initial_rect,
            }),
            cv: Condvar::new(),
            ready: AtomicBool::new(false),
        });

        let (init_tx, init_rx) = std::sync::mpsc::channel::<Result<(), String>>();
        let wake_bg = Arc::clone(&wake);
        let mpv_addr = mpv_handle as usize;
        let dpy_addr = wl_display as usize;
        let parent_addr = parent_wl_surface as usize;

        let handle = thread::Builder::new()
            .name("teldrive-mpv-gl".to_string())
            .spawn(move || {
                let run_res = run_gl_thread(
                    vt,
                    egl,
                    mpv_addr as *mut MpvHandle,
                    dpy_addr as *mut c_void,
                    parent_addr as *mut c_void,
                    wake_bg,
                    init_tx,
                );
                if let Err(err) = run_res {
                    eprintln!("teldrive-mpv-gl exited with error: {err}");
                }
            })
            .map_err(|e| format!("failed to spawn teldrive-mpv-gl thread: {e}"))?;

        match init_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => Ok(Self {
                wake,
                thread: Some(handle),
            }),
            Ok(Err(err)) => {
                let _ = handle.join();
                Err(err)
            }
            Err(_) => {
                if let Ok(mut st) = wake.state.lock() {
                    st.shutdown = true;
                    wake.cv.notify_all();
                }
                let _ = handle.join();
                Err("timed out initializing Wayland EGL mpv context".to_string())
            }
        }
    }

    pub fn is_ready(&self) -> bool {
        self.wake.ready.load(Ordering::Acquire)
    }

    pub fn set_rect(&self, rect: SurfaceRect) {
        if let Ok(mut st) = self.wake.state.lock() {
            if !st.has_rect || st.rect != rect {
                st.has_rect = true;
                st.rect = rect;
                st.rect_changed = true;
                st.dirty = true;
                self.wake.cv.notify_one();
            }
        }
    }
}

impl Drop for WaylandMpvGl {
    fn drop(&mut self) {
        if let Ok(mut st) = self.wake.state.lock() {
            st.shutdown = true;
            self.wake.cv.notify_all();
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn run_gl_thread(
    vt: Arc<MpvVtable>,
    egl: EglVtable,
    mpv_handle: *mut MpvHandle,
    wl_display: *mut c_void,
    parent_wl_surface: *mut c_void,
    wake: Arc<GlWake>,
    init_tx: std::sync::mpsc::Sender<Result<(), String>>,
) -> Result<(), String> {
    let fail = |msg: String| -> Result<(), String> {
        let _ = init_tx.send(Err(msg.clone()));
        Err(msg)
    };

    // 1. Connect to GPUI's Wayland display on our own private queue.
    let backend = unsafe { Backend::from_foreign_display(wl_display as *mut _) };
    let conn = Connection::from_backend(backend);
    let mut event_queue = conn.new_event_queue::<RegistryState>();
    let qh = event_queue.handle();
    let mut reg_state = RegistryState::default();
    let _registry = conn.display().get_registry(&qh, ());
    if let Err(err) = event_queue.roundtrip(&mut reg_state) {
        return fail(format!("Wayland registry roundtrip failed: {err}"));
    }

    let Some(compositor) = reg_state.compositor else {
        return fail("Wayland wl_compositor unavailable".to_string());
    };
    let Some(subcompositor) = reg_state.subcompositor else {
        return fail("Wayland wl_subcompositor unavailable".to_string());
    };
    let viewporter = reg_state.viewporter;

    let parent_id = match unsafe {
        ObjectId::from_ptr(WlSurface::interface(), parent_wl_surface as *mut _)
    } {
        Ok(id) => id,
        Err(err) => return fail(format!("invalid parent wl_surface handle: {err}")),
    };
    let parent_surface = match WlSurface::from_id(&conn, parent_id) {
        Ok(s) => s,
        Err(err) => return fail(format!("failed to wrap parent wl_surface: {err}")),
    };

    // 2. Create desynchronized subsurface placed BELOW GPUI's transparent surface,
    //    with an empty input region so all mouse events pass through to GPUI controls.
    let video_surface = compositor.create_surface(&qh, ());
    let empty_region = compositor.create_region(&qh, ());
    video_surface.set_input_region(Some(&empty_region));
    empty_region.destroy();

    let subsurface = subcompositor.get_subsurface(&video_surface, &parent_surface, &qh, ());
    subsurface.place_below(&parent_surface);
    subsurface.set_desync();

    let viewport = viewporter
        .as_ref()
        .map(|vp| vp.get_viewport(&video_surface, &qh, ()));

    let initial_rect = wake.state.lock().map(|s| s.rect).unwrap_or_default();
    let init_w = initial_rect.width.max(64);
    let init_h = initial_rect.height.max(64);
    let init_scale = initial_rect.scale.clamp(1.0, 4.0);
    let mut cur_phys_w = ((init_w as f32) * init_scale).round().max(64.0) as i32;
    let mut cur_phys_h = ((init_h as f32) * init_scale).round().max(64.0) as i32;

    subsurface.set_position(initial_rect.x, initial_rect.y);
    if let Some(ref vp) = viewport {
        vp.set_destination(init_w, init_h);
    } else {
        video_surface.set_buffer_scale(init_scale.ceil() as i32);
    }
    let _ = conn.flush();

    // 3. Create EGL display, GLES 3.0 context, and wl_egl_window surface.
    let egl_dpy = unsafe {
        if let Some(get_plat) = egl.get_platform_display {
            let d = get_plat(EGL_PLATFORM_WAYLAND_KHR, wl_display, std::ptr::null());
            if !d.is_null() {
                d
            } else {
                (egl.get_display)(wl_display)
            }
        } else {
            (egl.get_display)(wl_display)
        }
    };
    if egl_dpy.is_null() {
        return fail("eglGetDisplay(Wayland) returned null".to_string());
    }

    let mut major: EglInt = 0;
    let mut minor: EglInt = 0;
    if unsafe { (egl.initialize)(egl_dpy, &mut major, &mut minor) } != EGL_TRUE {
        return fail("eglInitialize failed".to_string());
    }
    // Prefer Desktop OpenGL Core (3.3+ -> Mesa returns 4.x Core) for native 16-bit
    // normalized textures (10-bit video), RGBA16F FBOs, and compute shaders (hdr-compute-peak).
    // Fall back to OpenGL ES 3.2 -> 3.1 -> 3.0 -> 2.0 when desktop GL is unavailable.
    let mut config: EglConfig = std::ptr::null_mut();
    let mut egl_ctx: EglContext = std::ptr::null_mut();

    if unsafe { (egl.bind_api)(EGL_OPENGL_API) } == EGL_TRUE {
        let cfg_attrs_gl: [EglInt; 13] = [
            EGL_SURFACE_TYPE,
            EGL_WINDOW_BIT,
            EGL_RENDERABLE_TYPE,
            EGL_OPENGL_BIT,
            EGL_RED_SIZE,
            8,
            EGL_GREEN_SIZE,
            8,
            EGL_BLUE_SIZE,
            8,
            EGL_ALPHA_SIZE,
            0,
            EGL_NONE,
        ];
        let mut gl_cfg: EglConfig = std::ptr::null_mut();
        let mut num_configs: EglInt = 0;
        let has_cfg = unsafe {
            (egl.choose_config)(
                egl_dpy,
                cfg_attrs_gl.as_ptr(),
                &mut gl_cfg,
                1,
                &mut num_configs,
            )
        } == EGL_TRUE
            && num_configs > 0;
        if has_cfg {
            let ctx_attrs_gl_core: [EglInt; 7] = [
                EGL_CONTEXT_MAJOR_VERSION,
                3,
                EGL_CONTEXT_MINOR_VERSION,
                3,
                EGL_CONTEXT_OPENGL_PROFILE_MASK,
                EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT,
                EGL_NONE,
            ];
            let ctx = unsafe {
                (egl.create_context)(
                    egl_dpy,
                    gl_cfg,
                    std::ptr::null_mut(),
                    ctx_attrs_gl_core.as_ptr(),
                )
            };
            if !ctx.is_null() {
                config = gl_cfg;
                egl_ctx = ctx;
            }
        }
    }

    if egl_ctx.is_null() {
        if unsafe { (egl.bind_api)(EGL_OPENGL_ES_API) } != EGL_TRUE {
            return fail("eglBindAPI(EGL_OPENGL_ES_API) failed".to_string());
        }
        let mut num_configs: EglInt = 0;
        let cfg_attrs_es3: [EglInt; 13] = [
            EGL_SURFACE_TYPE,
            EGL_WINDOW_BIT,
            EGL_RENDERABLE_TYPE,
            EGL_OPENGL_ES3_BIT,
            EGL_RED_SIZE,
            8,
            EGL_GREEN_SIZE,
            8,
            EGL_BLUE_SIZE,
            8,
            EGL_ALPHA_SIZE,
            0,
            EGL_NONE,
        ];
        let ok = unsafe {
            (egl.choose_config)(
                egl_dpy,
                cfg_attrs_es3.as_ptr(),
                &mut config,
                1,
                &mut num_configs,
            )
        } == EGL_TRUE
            && num_configs > 0;
        if !ok {
            let cfg_attrs_es2: [EglInt; 13] = [
                EGL_SURFACE_TYPE,
                EGL_WINDOW_BIT,
                EGL_RENDERABLE_TYPE,
                EGL_OPENGL_ES2_BIT,
                EGL_RED_SIZE,
                8,
                EGL_GREEN_SIZE,
                8,
                EGL_BLUE_SIZE,
                8,
                EGL_ALPHA_SIZE,
                0,
                EGL_NONE,
            ];
            if unsafe {
                (egl.choose_config)(
                    egl_dpy,
                    cfg_attrs_es2.as_ptr(),
                    &mut config,
                    1,
                    &mut num_configs,
                )
            } != EGL_TRUE
                || num_configs == 0
            {
                return fail("eglChooseConfig failed for Desktop GL and GLES3/GLES2".to_string());
            }
        }

        for &(maj, min) in &[(3, 2), (3, 1), (3, 0), (2, 0)] {
            let ctx_attrs: [EglInt; 5] = [
                EGL_CONTEXT_MAJOR_VERSION,
                maj,
                EGL_CONTEXT_MINOR_VERSION,
                min,
                EGL_NONE,
            ];
            egl_ctx = unsafe {
                (egl.create_context)(egl_dpy, config, std::ptr::null_mut(), ctx_attrs.as_ptr())
            };
            if !egl_ctx.is_null() {
                break;
            }
        }
        if egl_ctx.is_null() {
            return fail("eglCreateContext(GLES) failed".to_string());
        }
    }

    let wl_egl_win = unsafe {
        (egl.wl_egl_window_create)(
            video_surface.id().as_ptr() as *mut c_void,
            cur_phys_w,
            cur_phys_h,
        )
    };
    if wl_egl_win.is_null() {
        unsafe { (egl.destroy_context)(egl_dpy, egl_ctx) };
        return fail("wl_egl_window_create failed".to_string());
    }

    let egl_surf = unsafe {
        (egl.create_window_surface)(egl_dpy, config, wl_egl_win, std::ptr::null())
    };
    if egl_surf.is_null() {
        unsafe {
            (egl.wl_egl_window_destroy)(wl_egl_win);
            (egl.destroy_context)(egl_dpy, egl_ctx);
        }
        return fail("eglCreateWindowSurface failed".to_string());
    }

    if unsafe { (egl.make_current)(egl_dpy, egl_surf, egl_surf, egl_ctx) } != EGL_TRUE {
        unsafe {
            (egl.destroy_surface)(egl_dpy, egl_surf);
            (egl.wl_egl_window_destroy)(wl_egl_win);
            (egl.destroy_context)(egl_dpy, egl_ctx);
        }
        return fail("eglMakeCurrent failed".to_string());
    }
    // Non-blocking swap so mpv controls frame pacing cleanly via update callbacks.
    unsafe { (egl.swap_interval)(egl_dpy, 0) };

    // 4. Create libmpv OpenGL render context on this EGL thread.
    let api_gl = CString::new("opengl").unwrap();
    let mut gl_init = MpvOpenGLInitParams {
        get_proc_address: mpv_egl_get_proc_address,
        get_proc_address_ctx: egl.get_proc_address as *mut c_void,
    };
    let mut params = [
        MpvRenderParam {
            param_type: MPV_RENDER_PARAM_API_TYPE,
            data: api_gl.as_ptr() as *mut c_void,
        },
        MpvRenderParam {
            param_type: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
            data: (&mut gl_init as *mut MpvOpenGLInitParams) as *mut c_void,
        },
        MpvRenderParam {
            param_type: MPV_RENDER_PARAM_WL_DISPLAY,
            data: wl_display,
        },
        MpvRenderParam {
            param_type: MPV_RENDER_PARAM_INVALID,
            data: std::ptr::null_mut(),
        },
    ];

    let mut render_ctx: *mut MpvRenderContext = std::ptr::null_mut();
    let rc = unsafe { (vt.render_context_create)(&mut render_ctx, mpv_handle, params.as_mut_ptr()) };
    if rc < 0 || render_ctx.is_null() {
        let msg = vt.err_text(rc);
        unsafe {
            (egl.make_current)(
                egl_dpy,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            (egl.destroy_surface)(egl_dpy, egl_surf);
            (egl.wl_egl_window_destroy)(wl_egl_win);
            (egl.destroy_context)(egl_dpy, egl_ctx);
        }
        return fail(format!("mpv_render_context_create(opengl) failed: {msg}"));
    }

    unsafe {
        (vt.render_context_set_update_cb)(
            render_ctx,
            Some(on_mpv_gl_update),
            Arc::as_ptr(&wake) as *mut c_void,
        );
    }

    // Initialization succeeded!
    let _ = init_tx.send(Ok(()));

    let mut last_rect = initial_rect;
    let mut applied_first_rect = false;
    'render_loop: loop {
        let (rect, rect_changed) = {
            let mut st = match wake.state.lock() {
                Ok(g) => g,
                Err(_) => break 'render_loop,
            };
            while !st.shutdown && (!st.has_rect || (!st.dirty && !st.rect_changed)) {
                match wake.cv.wait_timeout(st, Duration::from_millis(100)) {
                    Ok((guard, _)) => st = guard,
                    Err(_) => break 'render_loop,
                }
            }
            if st.shutdown {
                break 'render_loop;
            }
            st.dirty = false;
            let rc = st.rect_changed;
            st.rect_changed = false;
            (st.rect, rc)
        };

        let first_commit = !applied_first_rect;
        if rect_changed && (first_commit || rect != last_rect) {
            let lw = rect.width.max(64);
            let lh = rect.height.max(64);
            let scale = rect.scale.clamp(1.0, 4.0);
            let pw = ((lw as f32) * scale).round().max(64.0) as i32;
            let ph = ((lh as f32) * scale).round().max(64.0) as i32;

            subsurface.set_position(rect.x, rect.y);
            if let Some(ref vp) = viewport {
                vp.set_destination(lw, lh);
            } else {
                video_surface.set_buffer_scale(scale.ceil() as i32);
            }
            if pw != cur_phys_w || ph != cur_phys_h {
                unsafe { (egl.wl_egl_window_resize)(wl_egl_win, pw, ph, 0, 0) };
                cur_phys_w = pw;
                cur_phys_h = ph;
            }
            let _ = conn.flush();
            last_rect = rect;
            applied_first_rect = true;
        }

        let flags = unsafe { (vt.render_context_update)(render_ctx) };
        if (flags & MPV_RENDER_UPDATE_FRAME) != 0 || rect_changed || first_commit {
            let mut fbo = MpvOpenGLFbo {
                fbo: 0,
                w: cur_phys_w,
                h: cur_phys_h,
                internal_format: 0,
            };
            let mut flip_y: c_int = 1;
            let mut render_params = [
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_OPENGL_FBO,
                    data: (&mut fbo as *mut MpvOpenGLFbo) as *mut c_void,
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_FLIP_Y,
                    data: (&mut flip_y as *mut c_int) as *mut c_void,
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_INVALID,
                    data: std::ptr::null_mut(),
                },
            ];
            let rrc = unsafe { (vt.render_context_render)(render_ctx, render_params.as_mut_ptr()) };
            if rrc >= 0 {
                unsafe { (egl.swap_buffers)(egl_dpy, egl_surf) };
                let _ = conn.flush();
                if first_commit {
                    wake.ready.store(true, Ordering::Release);
                }
            }
        }
    }

    // 5. Clean teardown in strict order: mpv render ctx first (while EGL context is current),
    //    then EGL surface/context, then Wayland subsurface.
    unsafe {
        (vt.render_context_set_update_cb)(render_ctx, None, std::ptr::null_mut());
        (vt.render_context_free)(render_ctx);
        (egl.make_current)(
            egl_dpy,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        (egl.destroy_surface)(egl_dpy, egl_surf);
        (egl.wl_egl_window_destroy)(wl_egl_win);
        (egl.destroy_context)(egl_dpy, egl_ctx);
    }
    if let Some(vp) = viewport {
        vp.destroy();
    }
    subsurface.destroy();
    video_surface.destroy();
    let _ = conn.flush();
    Ok(())
}
