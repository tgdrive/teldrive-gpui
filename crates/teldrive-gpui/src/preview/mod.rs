//! Unified full-viewport File Preview Overlay matching `teldrive/ui/src/components/file-preview-dialog.tsx`.
//!
//! Supports:
//! - Image Viewer (zoom 25%–500%, wheel zoom, pan, 90° rotate, bottom glass pill)
//! - Video Player (`libmpv` + exact `@videojs/react` v10 skin port)
//! - Audio Player (elevated glass card + `libmpv` audio-only playback)
//! - Code & Text Viewer (syntax tinting, line numbers, wrap toggle, copy, in-file search)
//! - Native PDF Reader (`pdfcraft-render` + custom GPUI UI)

pub mod audio_viewer;
pub mod code_viewer;
pub mod image_viewer;
pub mod mpv;
#[cfg(target_os = "linux")]
pub mod mpv_gl;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub mod mpv_native;
pub mod pdf_viewer;
pub mod video_skin;

use std::cell::Cell;
use std::time::Duration;

use gpui::{
    AnyElement, Context, Focusable as _, FontWeight, InteractiveElement as _, IntoElement,
    KeyDownEvent,
    MouseButton, ParentElement, StatefulInteractiveElement as _, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use heroui_components::{ActiveHeroTheme as _, Button, HeroSize, Sizable as _};
use teldrive_api::types::FileKind;
use uuid::Uuid;

use crate::TeldriveApp;
use crate::assets::{file_type_icon, icon_svg, icons};
use crate::format::format_bytes;
use crate::preview::code_viewer::{CodeViewerState, MAX_TEXT_PREVIEW_BYTES};
use crate::preview::image_viewer::ImageViewerState;
use crate::preview::mpv::CaptionStyleConfig;
use crate::preview::pdf_viewer::PdfViewerState;
use crate::preview::video_skin::VideoPlayerState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewerKind {
    Image,
    Video,
    Audio,
    Pdf,
    Text,
}

impl ViewerKind {
    pub fn badge_label(self) -> &'static str {
        match self {
            Self::Image => "Image",
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Pdf => "PDF",
            Self::Text => "Code / Text",
        }
    }
}

pub fn classify_file(name: &str, mime_type: Option<&str>, kind: FileKind) -> Option<ViewerKind> {
    if kind == FileKind::Folder {
        return None;
    }
    let lower = name.to_ascii_lowercase();
    let mime = mime_type.unwrap_or("").to_ascii_lowercase();

    if mime.starts_with("image/")
        || matches!(
            ext_of(&lower),
            Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" | "avif" | "tiff")
        )
    {
        return Some(ViewerKind::Image);
    }

    if mime.starts_with("video/")
        || matches!(
            ext_of(&lower),
            Some("mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "ts" | "flv" | "wmv" | "ogv")
        )
    {
        return Some(ViewerKind::Video);
    }

    if mime.starts_with("audio/")
        || matches!(
            ext_of(&lower),
            Some("mp3" | "flac" | "wav" | "ogg" | "m4a" | "aac" | "opus" | "wma")
        )
    {
        return Some(ViewerKind::Audio);
    }

    if mime == "application/pdf" || ext_of(&lower) == Some("pdf") {
        return Some(ViewerKind::Pdf);
    }

    if mime.starts_with("text/")
        || matches!(
            mime.as_str(),
            "application/json"
                | "application/xml"
                | "application/javascript"
                | "application/typescript"
                | "application/x-yaml"
                | "application/toml"
                | "application/x-sh"
        )
        || matches!(
            ext_of(&lower),
            Some(
                "txt"
                    | "md"
                    | "markdown"
                    | "rs"
                    | "ts"
                    | "tsx"
                    | "js"
                    | "jsx"
                    | "mjs"
                    | "cjs"
                    | "py"
                    | "go"
                    | "json"
                    | "yaml"
                    | "yml"
                    | "toml"
                    | "ini"
                    | "cfg"
                    | "conf"
                    | "env"
                    | "sh"
                    | "bash"
                    | "zsh"
                    | "fish"
                    | "nix"
                    | "sql"
                    | "html"
                    | "htm"
                    | "css"
                    | "scss"
                    | "xml"
                    | "svg"
                    | "c"
                    | "h"
                    | "cpp"
                    | "hpp"
                    | "java"
                    | "kt"
                    | "swift"
                    | "rb"
                    | "php"
                    | "csv"
                    | "log"
                    | "srt"
                    | "vtt"
                    | "ass"
                    | "dockerfile"
                    | "makefile"
            )
        )
    {
        return Some(ViewerKind::Text);
    }

    None
}

fn ext_of(lower: &str) -> Option<&str> {
    lower.rsplit_once('.').map(|(_, ext)| ext)
}

#[derive(Clone, Debug)]
pub struct PreviewItem {
    pub id: Uuid,
    pub name: String,
    pub mime_type: Option<String>,
    pub size: Option<i64>,
    pub kind: ViewerKind,
}

pub struct PreviewState {
    pub items: Vec<PreviewItem>,
    pub current_index: usize,
    pub fullscreen: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub load_generation: u64,
    pub image: ImageViewerState,
    pub code: CodeViewerState,
    pub video: VideoPlayerState,
    pub pdf: PdfViewerState,
    pub needs_focus: Cell<bool>,
}

impl PreviewState {
    pub fn new(items: Vec<PreviewItem>, current_index: usize) -> Self {
        Self {
            items,
            current_index,
            fullscreen: false,
            loading: true,
            error: None,
            load_generation: 0,
            image: ImageViewerState::new(),
            code: CodeViewerState::new(),
            video: VideoPlayerState::new(),
            pdf: PdfViewerState::new(),
            needs_focus: Cell::new(true),
        }
    }

    pub fn current_item(&self) -> Option<&PreviewItem> {
        self.items.get(self.current_index)
    }

    pub fn has_prev(&self) -> bool {
        self.current_index > 0
    }

    pub fn has_next(&self) -> bool {
        self.current_index + 1 < self.items.len()
    }
}

impl TeldriveApp {
    pub fn caption_style_config(&self) -> CaptionStyleConfig {
        let (delay_secs, pos_percent) = self
            .preview
            .as_ref()
            .map(|p| (p.video.caption_delay, p.video.caption_pos))
            .unwrap_or((0.0, 0));
        CaptionStyleConfig {
            font_family: self.pref_caption_font_family.to_string(),
            font_size: self.pref_caption_font_size.to_string(),
            edge_style: self.pref_caption_edge_style.to_string(),
            font_scale: self.pref_caption_font_scale,
            text_opacity: self.pref_caption_text_opacity,
            bg_opacity: self.pref_caption_bg_opacity,
            text_color: self.pref_caption_text_color.to_string(),
            bg_color: self.pref_caption_bg_color.to_string(),
            edge_color: self.pref_caption_edge_color.to_string(),
            delay_secs,
            pos_percent,
        }
    }

    pub fn sync_mpv_caption_style(&mut self) {
        let cfg = self.caption_style_config();
        if let Some(ref p) = self.preview
            && let Some(ref engine) = p.video.engine
        {
            engine.apply_caption_style(&cfg);
        }
    }

    pub fn open_preview(
        &mut self,
        items: Vec<PreviewItem>,
        start_index: usize,
        cx: &mut Context<Self>,
    ) {
        if items.is_empty() || start_index >= items.len() {
            return;
        }
        self.preview = Some(PreviewState::new(items, start_index));
        self.load_current_preview_item(cx);
        self.ensure_preview_media_loop(cx);
        cx.notify();
    }

    fn retire_video(
        evicted: Option<std::sync::Arc<gpui::RenderImage>>,
        retiring: Option<mpv::MpvEngine>,
        cx: &mut Context<Self>,
    ) {
        if let Some(img) = evicted {
            cx.drop_image(img, None);
        }
        if let Some(engine) = retiring {
            let bg = cx.background_executor().clone();
            cx.background_executor()
                .spawn(async move {
                    // Keep the paused Wayland subsurface alive for ~4 frames so GPUI
                    // paints and commits the opaque app window before teardown,
                    // preventing any desktop wallpaper flash on close.
                    bg.timer(Duration::from_millis(65)).await;
                    drop(engine);
                })
                .detach();
        }
    }

    pub fn close_preview(&mut self, cx: &mut Context<Self>) {
        if let Some(ref mut p) = self.preview {
            let (evicted, retiring) = p.video.stop();
            Self::retire_video(evicted, retiring, cx);
        }
        self.preview = None;
        cx.notify();
    }

    pub fn step_preview(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(ref mut p) = self.preview else {
            return;
        };
        let next = (p.current_index as isize + delta)
            .clamp(0, (p.items.len().saturating_sub(1)) as isize) as usize;
        if next == p.current_index {
            return;
        }
        let (evicted, retiring) = p.video.stop();
        Self::retire_video(evicted, retiring, cx);
        if let Some(ref mut p) = self.preview {
            p.current_index = next;
        }
        self.load_current_preview_item(cx);
        cx.notify();
    }

    fn load_current_preview_item(&mut self, cx: &mut Context<Self>) {
        let Some(ref mut p) = self.preview else {
            return;
        };
        p.load_generation += 1;
        let generation = p.load_generation;
        p.loading = true;
        p.error = None;
        p.image = ImageViewerState::new();
        p.code = CodeViewerState::new();
        p.pdf = PdfViewerState::new();
        let (evicted, retiring) = p.video.stop();
        Self::retire_video(evicted, retiring, cx);

        let Some(item) = p.current_item().cloned() else {
            return;
        };

        if self.demo_mode {
            p.loading = false;
            match item.kind {
                ViewerKind::Text => {
                    let sample = format!(
                        "// Demo preview for {}\nfn main() {{\n    println!(\"Hello from Teldrive GPUI!\");\n}}\n",
                        item.name
                    );
                    p.code.load_text(&item.name, sample.as_bytes(), item.size);
                }
                _ => {
                    p.error = Some(
                        "Connect a Teldrive server to stream live files in preview.".to_string(),
                    );
                }
            }
            return;
        }

        match item.kind {
            ViewerKind::Video | ViewerKind::Audio => {
                let url = self.api.file_content_url(item.id, &item.name);
                let cookie = self.api.cookie_header_for_server();
                let cfg = self.caption_style_config();
                let audio_only = item.kind == ViewerKind::Audio;
                let native_window = self.native_window;
                if let Some(ref mut p) = self.preview {
                    p.loading = false;
                    p.video.open_stream(
                        url,
                        cookie.as_deref(),
                        audio_only,
                        &cfg,
                        native_window,
                    );
                }
            }
            ViewerKind::Image | ViewerKind::Text | ViewerKind::Pdf => {
                let api = self.api.clone();
                let max_bytes = match item.kind {
                    ViewerKind::Text => Some(MAX_TEXT_PREVIEW_BYTES),
                    ViewerKind::Image => Some(32 * 1024 * 1024),
                    ViewerKind::Pdf => Some(128 * 1024 * 1024),
                    _ => None,
                };
                let use_reader_cache =
                    item.kind == ViewerKind::Pdf && self.pref_reader_cache_enabled;
                let reader_limit_mib = self.pref_reader_cache_limit_mib;
                let cache_path = crate::prefs::reader_cache_dir()
                    .join(format!("{}.pdf", item.id));
                cx.spawn(async move |this, cx| {
                    let cached_bytes = if use_reader_cache {
                        std::fs::read(&cache_path).ok().filter(|b| !b.is_empty())
                    } else {
                        None
                    };
                    let res = if let Some(bytes) = cached_bytes {
                        Ok((bytes, Some("application/pdf".to_string())))
                    } else {
                        match gpui_tanstack::tokio_runtime()
                            .spawn(async move { api.fetch_file_bytes(item.id, max_bytes).await })
                            .await
                        {
                            Ok(Ok((bytes, ct))) => {
                                if use_reader_cache {
                                    if let Some(parent) = cache_path.parent() {
                                        let _ = std::fs::create_dir_all(parent);
                                    }
                                    let _ = std::fs::write(&cache_path, &bytes);
                                    crate::prefs::trim_reader_cache(reader_limit_mib);
                                }
                                Ok((bytes, ct))
                            }
                            Ok(Err(e)) => Err(e.to_string()),
                            Err(err) => Err(format!("Task join error: {err}")),
                        }
                    };
                    let _ = this.update(cx, |app, cx| {
                        if use_reader_cache {
                            let (files, bytes) = crate::prefs::reader_cache_usage();
                            app.pref_reader_cache_files = files;
                            app.pref_reader_cache_bytes = bytes;
                        }
                        let Some(ref mut p) = app.preview else {
                            return;
                        };
                        if p.load_generation != generation {
                            return;
                        }
                        p.loading = false;
                        match res {
                            Ok((bytes, _ct)) => match item.kind {
                                ViewerKind::Image => {
                                    if let Err(err) = p.image.load_bytes(&bytes) {
                                        p.error = Some(err);
                                    }
                                }
                                ViewerKind::Text => {
                                    p.code.load_text(&item.name, &bytes, item.size);
                                }
                                ViewerKind::Pdf => {
                                    p.pdf.load_bytes(bytes);
                                }
                                _ => {}
                            },
                            Err(err) => {
                                p.error = Some(format!("Failed to load file: {err}"));
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    fn ensure_preview_media_loop(&mut self, cx: &mut Context<Self>) {
        if self.preview_media_loop_active {
            return;
        }
        self.preview_media_loop_active = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let keep_running = this
                    .update(cx, |app, cx| {
                        let Some(ref mut p) = app.preview else {
                            app.preview_media_loop_active = false;
                            return false;
                        };
                        if p.video.engine.is_some() {
                            let (changed, evicted) = p.video.tick(1280, 720);
                            if let Some(old_frame) = evicted {
                                cx.drop_image(old_frame, None);
                            }
                            if changed {
                                cx.notify();
                            }
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep_running {
                    break;
                }
            }
        })
        .detach();
    }
}

pub fn handle_preview_key_down(
    app: &mut TeldriveApp,
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> bool {
    let Some(ref p) = app.preview else {
        return false;
    };
    let Some(item) = p.current_item().cloned() else {
        return false;
    };
    let key = event.keystroke.key.as_str();
    let mods = event.keystroke.modifiers;

    let find_focused = app
        .preview_find_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let pwd_focused = app
        .pdf_password_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let page_focused = app
        .pdf_page_input
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);

    if key == "escape" {
        if pwd_focused || page_focused {
            window.focus(&app.preview_focus_handle, cx);
            return true;
        }
        if let Some(ref mut p) = app.preview {
            if p.video.settings_menu.is_some() || p.video.context_menu_pos.is_some() {
                p.video.settings_menu = None;
                p.video.context_menu_pos = None;
                cx.notify();
                return true;
            }
            if p.fullscreen {
                p.fullscreen = false;
                app.preview_owned_fullscreen = false;
                if window.is_fullscreen() {
                    window.toggle_fullscreen();
                }
                cx.notify();
                return true;
            }
            if p.pdf.find_open || find_focused {
                p.pdf.find_open = false;
                window.focus(&app.preview_focus_handle, cx);
                cx.notify();
                return true;
            }
        }
        app.close_preview(cx);
        return true;
    }

    // Handle Enter inside preview text inputs, and let normal typing pass through.
    if find_focused || pwd_focused || page_focused {
        if key == "enter" {
            if pwd_focused {
                let pwd = app.pdf_password_input.read(cx).value().to_string();
                if let Some(ref mut p) = app.preview {
                    p.pdf.unlock_with_password(pwd);
                    if !p.pdf.needs_password {
                        window.focus(&app.preview_focus_handle, cx);
                    }
                    cx.notify();
                }
                return true;
            }
            if find_focused {
                if let Some(ref mut p) = app.preview {
                    if item.kind == ViewerKind::Pdf {
                        p.pdf.step_find(if mods.shift { -1 } else { 1 });
                    } else if item.kind == ViewerKind::Text {
                        if mods.shift {
                            p.code.prev_match();
                        } else {
                            p.code.next_match();
                        }
                    }
                    cx.notify();
                }
                return true;
            }
            if page_focused {
                let raw = app.pdf_page_input.read(cx).value().trim().to_string();
                if let Ok(page_1based) = raw.parse::<usize>()
                    && let Some(ref mut p) = app.preview
                {
                    p.pdf.go_to_page(page_1based.saturating_sub(1));
                    cx.notify();
                }
                window.focus(&app.preview_focus_handle, cx);
                return true;
            }
        }
        if key == "f" && (mods.control || mods.platform) {
            let fh = app.preview_find_input.read(cx).focus_handle(cx);
            window.focus(&fh, cx);
            return true;
        }
        return false;
    }

    // Video / Audio hotkeys (matching `@videojs/react` v10 skin)
    if matches!(item.kind, ViewerKind::Video | ViewerKind::Audio) {
        if let Some(ref mut p) = app.preview {
            match key {
                "space" | "k" => {
                    if let Some(ref engine) = p.video.engine {
                        engine.toggle_pause();
                        p.video.touch();
                        cx.notify();
                    }
                    return true;
                }
                "m" => {
                    let muted = p.video.snapshot.muted;
                    if let Some(ref engine) = p.video.engine {
                        engine.set_muted(!muted);
                        p.video.touch();
                        cx.notify();
                    }
                    return true;
                }
                "left" => {
                    if let Some(ref engine) = p.video.engine {
                        engine.seek_relative(-5.0);
                        p.video.touch();
                        cx.notify();
                    }
                    return true;
                }
                "right" => {
                    if let Some(ref engine) = p.video.engine {
                        engine.seek_relative(5.0);
                        p.video.touch();
                        cx.notify();
                    }
                    return true;
                }
                "j" => {
                    if let Some(ref engine) = p.video.engine {
                        engine.seek_relative(-10.0);
                        p.video.touch();
                        cx.notify();
                    }
                    return true;
                }
                "l" => {
                    if let Some(ref engine) = p.video.engine {
                        engine.seek_relative(10.0);
                        p.video.touch();
                        cx.notify();
                    }
                    return true;
                }
                "up" => {
                    let vol = (p.video.snapshot.volume + 5.0).min(100.0);
                    if let Some(ref engine) = p.video.engine {
                        engine.set_volume(vol);
                        p.video.touch();
                        cx.notify();
                    }
                    return true;
                }
                "down" => {
                    let vol = (p.video.snapshot.volume - 5.0).max(0.0);
                    if let Some(ref engine) = p.video.engine {
                        engine.set_volume(vol);
                        p.video.touch();
                        cx.notify();
                    }
                    return true;
                }
                "f" => {
                    p.fullscreen = !p.fullscreen;
                    let fs = p.fullscreen;
                    p.video.touch();
                    app.preview_owned_fullscreen = fs;
                    if window.is_fullscreen() != fs {
                        window.toggle_fullscreen();
                    }
                    cx.notify();
                    return true;
                }
                "c" => {
                    p.video.toggle_captions();
                    p.video.touch();
                    cx.notify();
                    return true;
                }
                "a" if item.kind == ViewerKind::Video => {
                    p.video.cycle_aspect_ratio();
                    cx.notify();
                    return true;
                }
                "home" => {
                    if let Some(ref engine) = p.video.engine {
                        engine.seek_absolute(0.0);
                        p.video.touch();
                        cx.notify();
                    }
                    return true;
                }
                "end" => {
                    let dur = p.video.snapshot.duration;
                    if dur > 0.0
                        && let Some(ref engine) = p.video.engine
                    {
                        engine.seek_absolute((dur - 0.5).max(0.0));
                        p.video.touch();
                        cx.notify();
                    }
                    return true;
                }
                ">" | "." => {
                    p.video.step_speed(1);
                    p.video.touch();
                    cx.notify();
                    return true;
                }
                "<" | "," => {
                    p.video.step_speed(-1);
                    p.video.touch();
                    cx.notify();
                    return true;
                }
                d if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() => {
                    let pct = (d.as_bytes()[0] - b'0') as f64 / 10.0;
                    let dur = p.video.snapshot.duration;
                    if dur > 0.0
                        && let Some(ref engine) = p.video.engine
                    {
                        engine.seek_absolute(dur * pct);
                        p.video.touch();
                        cx.notify();
                    }
                    return true;
                }
                _ => {}
            }
        }
    }

    // Image hotkeys
    if item.kind == ViewerKind::Image {
        if let Some(ref mut p) = app.preview {
            match key {
                "+" | "=" => {
                    p.image.zoom_in();
                    cx.notify();
                    return true;
                }
                "-" => {
                    p.image.zoom_out();
                    cx.notify();
                    return true;
                }
                "0" => {
                    p.image.reset_view();
                    cx.notify();
                    return true;
                }
                "r" => {
                    p.image.rotate_cw();
                    cx.notify();
                    return true;
                }
                _ => {}
            }
        }
    }

    // PDF Reader hotkeys (standard desktop PDF reader navigation)
    if item.kind == ViewerKind::Pdf {
        if let Some(ref mut p) = app.preview {
            match key {
                "down" | "j" => {
                    p.pdf.scroll_canvas_by(110.0);
                    cx.notify();
                    return true;
                }
                "up" | "k" => {
                    p.pdf.scroll_canvas_by(-110.0);
                    cx.notify();
                    return true;
                }
                "space" => {
                    let delta = if mods.shift { -520.0 } else { 520.0 };
                    p.pdf.scroll_canvas_by(delta);
                    cx.notify();
                    return true;
                }
                "left" | "pageup" | "p" => {
                    p.pdf.prev_page();
                    cx.notify();
                    return true;
                }
                "right" | "pagedown" | "n" => {
                    p.pdf.next_page();
                    cx.notify();
                    return true;
                }
                "home" => {
                    p.pdf.go_to_page(0);
                    cx.notify();
                    return true;
                }
                "end" => {
                    let last = p.pdf.page_count().saturating_sub(1);
                    p.pdf.go_to_page(last);
                    cx.notify();
                    return true;
                }
                "+" | "=" => {
                    p.pdf.zoom_in();
                    cx.notify();
                    return true;
                }
                "-" | "_" => {
                    p.pdf.zoom_out();
                    cx.notify();
                    return true;
                }
                "0" => {
                    p.pdf.reset_zoom();
                    cx.notify();
                    return true;
                }
                "w" => {
                    p.pdf.fit_width();
                    cx.notify();
                    return true;
                }
                "r" => {
                    if mods.shift {
                        p.pdf.rotate_ccw();
                    } else {
                        p.pdf.rotate_cw();
                    }
                    cx.notify();
                    return true;
                }
                "s" => {
                    p.pdf.toggle_default_sidebar();
                    cx.notify();
                    return true;
                }
                "f" if mods.control || mods.platform => {
                    p.pdf.find_open = true;
                    let fh = app.preview_find_input.read(cx).focus_handle(cx);
                    window.focus(&fh, cx);
                    cx.notify();
                    return true;
                }
                "/" => {
                    p.pdf.find_open = true;
                    let fh = app.preview_find_input.read(cx).focus_handle(cx);
                    window.focus(&fh, cx);
                    cx.notify();
                    return true;
                }
                "enter" if p.pdf.find_open && !p.pdf.find_matches.is_empty() => {
                    p.pdf.step_find(if mods.shift { -1 } else { 1 });
                    cx.notify();
                    return true;
                }
                _ => {}
            }
        }
    }

    // Global prev/next file navigation (when not consumed by video seek)
    match key {
        "left" => {
            app.step_preview(-1, cx);
            true
        }
        "right" => {
            app.step_preview(1, cx);
            true
        }
        _ => false,
    }
}

pub fn render_preview_overlay(
    app: &TeldriveApp,
    window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> Option<AnyElement> {
    let preview = app.preview.as_ref()?;
    let item = preview.current_item()?;
    let c = cx.hero_theme().colors;
    let entity = cx.entity().clone();
    if preview.needs_focus.replace(false) {
        window.focus(&app.preview_focus_handle, cx);
    }

    let backdrop_bg = gpui::hsla(0.0, 0.0, 0.03, 0.90);
    let header_bg = gpui::hsla(0.0, 0.0, 0.07, 0.92);
    let header_border = gpui::hsla(0.0, 0.0, 1.0, 0.12);
    let header_fg = gpui::hsla(0.0, 0.0, 0.96, 1.0);
    let header_muted = gpui::hsla(0.0, 0.0, 0.68, 1.0);
    let header_hover = gpui::hsla(0.0, 0.0, 1.0, 0.12);

    let icon_path = file_type_icon(&item.name, item.mime_type.as_deref(), false);
    let size_text = item.size.map(format_bytes).unwrap_or_default();
    let count_text = format!("{} / {}", preview.current_index + 1, preview.items.len());
    let can_prev = preview.has_prev();
    let can_next = preview.has_next();
    let is_fullscreen = preview.fullscreen;

    let header = div()
        .h(px(54.0))
        .px(px(16.0))
        .bg(header_bg)
        .border_b_1()
        .border_color(header_border)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(icon_svg(icon_path, 18.0, c.accent))
                .child(
                    div()
                        .min_w_0()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(header_fg)
                        .truncate()
                        .child(item.name.clone()),
                )
                .child(
                    div()
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded_full()
                        .bg(gpui::hsla(c.accent.h, c.accent.s, c.accent.l, 0.18))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c.accent)
                        .child(item.kind.badge_label()),
                )
                .when(!size_text.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(12.0))
                            .text_color(header_muted)
                            .child(size_text),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .when(preview.items.len() > 1, |d| {
                    d.child(
                        div()
                            .text_size(px(12.0))
                            .text_color(header_muted)
                            .mr(px(4.0))
                            .child(count_text),
                    )
                    .child(header_icon_btn(
                        "preview-prev",
                        icons::CHEVRON_LEFT,
                        if can_prev { header_fg } else { header_muted },
                        header_hover,
                        {
                            let entity = entity.clone();
                            move |_, _, cx| {
                                if can_prev {
                                    entity.update(cx, |this, cx| this.step_preview(-1, cx));
                                }
                            }
                        },
                    ))
                    .child(header_icon_btn(
                        "preview-next",
                        icons::CHEVRON_RIGHT,
                        if can_next { header_fg } else { header_muted },
                        header_hover,
                        {
                            let entity = entity.clone();
                            move |_, _, cx| {
                                if can_next {
                                    entity.update(cx, |this, cx| this.step_preview(1, cx));
                                }
                            }
                        },
                    ))
                })
                .child(header_icon_btn(
                    "preview-copy-link",
                    icons::COPY_ARROW_RIGHT,
                    header_fg,
                    header_hover,
                    {
                        let entity = entity.clone();
                        let dl_id = item.id;
                        let dl_name = item.name.clone();
                        move |_, _, cx| {
                            let dl_name = dl_name.clone();
                            entity.update(cx, |this, cx| {
                                let url = this.api.file_download_url(dl_id, &dl_name);
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(url));
                                this.set_toast("Download link copied to clipboard", cx);
                            });
                        }
                    },
                ))
                .child(header_icon_btn(
                    "preview-download",
                    icons::ARROW_DOWN_TO_LINE,
                    header_fg,
                    header_hover,
                    {
                        let entity = entity.clone();
                        let dl_id = item.id;
                        let dl_name = item.name.clone();
                        let dl_size = item.size;
                        move |_, _, cx| {
                            let dl_name = dl_name.clone();
                            entity.update(cx, |this, cx| {
                                crate::transfers::start_download(
                                    this, dl_id, dl_name, dl_size, cx,
                                );
                            });
                        }
                    },
                ))
                .child(header_icon_btn(
                    "preview-expand",
                    if is_fullscreen {
                        icons::CHEVRONS_COLLAPSE_UP_RIGHT
                    } else {
                        icons::CHEVRONS_EXPAND_UP_RIGHT
                    },
                    header_fg,
                    header_hover,
                    {
                        let entity = entity.clone();
                        move |_, window, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    p.fullscreen = !p.fullscreen;
                                    this.preview_owned_fullscreen = p.fullscreen;
                                    if window.is_fullscreen() != p.fullscreen {
                                        window.toggle_fullscreen();
                                    }
                                    cx.notify();
                                }
                            });
                        }
                    },
                ))
                .child(header_icon_btn(
                    "preview-close",
                    icons::XMARK,
                    header_fg,
                    header_hover,
                    {
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| this.close_preview(cx));
                        }
                    },
                )),
        );

    let body: AnyElement = if preview.loading {
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(icon_svg(icons::ARROWS_ROTATE_RIGHT, 18.0, c.accent))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .text_color(header_fg)
                            .child("Loading preview…"),
                    ),
            )
            .into_any_element()
    } else if let Some(ref err) = preview.error {
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .child(
                div()
                    .max_w(px(460.0))
                    .p(px(24.0))
                    .rounded(px(18.0))
                    .bg(c.surface)
                    .border_1()
                    .border_color(c.border)
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(12.0))
                    .child(icon_svg(icon_path, 36.0, c.muted))
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c.foreground)
                            .child("Preview unavailable"),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(c.muted)
                            .child(err.clone()),
                    )
                    .child(
                        Button::new("preview-err-close")
                            .label("Close")
                            .secondary()
                            .with_size(HeroSize::Sm)
                            .on_click({
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| this.close_preview(cx));
                                }
                            }),
                    ),
            )
            .into_any_element()
    } else {
        match item.kind {
            ViewerKind::Image => image_viewer::render_image_viewer(app, window, cx),
            ViewerKind::Text => {
                code_viewer::render_code_viewer(app, &app.preview_find_input, window, cx)
            }
            ViewerKind::Video => video_skin::render_video_player(app, window, cx),
            ViewerKind::Audio => audio_viewer::render_audio_viewer(app, window, cx),
            ViewerKind::Pdf => pdf_viewer::render_pdf_viewer(
                app,
                &app.preview_find_input,
                &app.pdf_password_input,
                window,
                cx,
            ),
        }
    };

    let video_gpu = preview.video.uses_gpu_subsurface();
    let video_gpu_ready = preview.video.is_gpu_surface_ready();
    let overlay_header_in_fs = is_fullscreen && item.kind == ViewerKind::Video;
    let show_overlay_header = overlay_header_in_fs && preview.video.controls_visible();

    let mut modal_shell = div()
        .id("preview-dialog-shell")
        .relative()
        .track_focus(&app.preview_focus_handle)
        .size_full()
        .when(!is_fullscreen && !video_gpu, |d| {
            d.rounded(px(16.0))
                .border_1()
                .border_color(header_border)
        })
        .bg(if video_gpu_ready {
            gpui::transparent_black()
        } else {
            gpui::hsla(0.0, 0.0, 0.03, 1.0)
        })
        .overflow_hidden()
        .flex()
        .flex_col()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
            if handle_preview_key_down(this, event, window, cx) {
                cx.stop_propagation();
            }
        }));

    if overlay_header_in_fs {
        modal_shell = modal_shell.child(body);
        if show_overlay_header {
            modal_shell = modal_shell.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .child(header),
            );
        }
    } else {
        modal_shell = modal_shell.child(header).child(body);
    }

    Some(
        gpui::deferred(
            div()
                .id("preview-overlay-backdrop")
                .absolute()
                .inset_0()
                .bg(if video_gpu_ready {
                    gpui::transparent_black()
                } else {
                    backdrop_bg
                })
                .when(!is_fullscreen && !video_gpu, |d| d.p(px(24.0)))
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(MouseButton::Left, {
                    let entity = entity.clone();
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| this.close_preview(cx));
                    }
                })
                .child(modal_shell),
        )
        .with_priority(40)
        .into_any_element(),
    )
}

fn header_icon_btn(
    id: &'static str,
    icon: &'static str,
    fg: gpui::Hsla,
    hover: gpui::Hsla,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .size(px(32.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .on_click(on_click)
        .child(icon_svg(icon, 15.0, fg))
}
