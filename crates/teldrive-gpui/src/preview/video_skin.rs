//! Exact GPUI port of Teldrive's `@videojs/react` v10 skin (`video-skin.tsx`) backed by `libmpv`.
//!
//! Includes:
//! - Buffering indicator & error dialog overlay
//! - Center playback feedback & click (play/pause) + double-click (fullscreen) gestures
//! - Bottom gradient control bar with auto-hide on inactivity
//! - Interactive `TimeSlider` (track, buffer range, accent fill, thumb, click-to-seek)
//! - Left cluster: Play/Pause/Restart, `-10s`, `+10s`, Mute/Volume with hover vertical `VolumePopover`, `Time.Value` (click to toggle remaining time)
//! - Right cluster: Captions (`CC`), Settings `Menu` popover (Audio tracks, Speed radio group, Subtitles + Caption Styles synced to `libmpv`), Loop, Fullscreen
//! - Right-click `ContextMenu` (Play/Pause, Loop, Mute, Copy stream URL)

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, ClipboardItem, Context, FontWeight, ImageSource, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit,
    ParentElement,
    SharedString, StatefulInteractiveElement as _, Styled, StyledImage as _, Window, div, img,
    prelude::FluentBuilder as _, px, relative,
};
use heroui_components::ActiveHeroTheme as _;

use crate::TeldriveApp;
use crate::assets::{icon_svg, icons};
use crate::preview::mpv::{AspectRatioPreset, CaptionStyleConfig, MpvEngine, MpvSnapshot};

pub const PLAYBACK_RATES: &[f64] = &[0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsSubmenu {
    Root,
    Audio,
    Speed,
    AspectRatio,
    Subtitles,
    CaptionStyle,
}

pub struct VideoPlayerState {
    pub engine: Option<MpvEngine>,
    pub snapshot: MpvSnapshot,
    pub stream_url: String,
    pub error: Option<String>,
    pub show_remaining: bool,
    pub volume_popover_open: bool,
    pub vol_btn_hovered: bool,
    pub vol_popover_hovered: bool,
    pub settings_menu: Option<SettingsSubmenu>,
    pub context_menu_pos: Option<(f32, f32)>,
    pub last_activity: Instant,
    pub controls_hovered: bool,
    pub last_click_at: Option<Instant>,
    pub caption_delay: f64,
    pub caption_pos: i64,
    pub last_sid: Option<i64>,
    pub last_snapshot_poll: Option<Instant>,
    pub gpu_surface_was_ready: bool,
    pub aspect_ratio: AspectRatioPreset,
    pub osd_message: Option<(String, Instant)>,
    pub slider_bounds: Arc<Mutex<Option<(f32, f32)>>>,
    pub scrubbing: bool,
    pub scrub_ratio: Option<f32>,
    pub hover_ratio: Option<f32>,
    pub last_scrub_seek: Option<Instant>,
    pub seek_hold: Option<(f64, Instant)>,
    pub vol_slider_bounds: Arc<Mutex<Option<(f32, f32)>>>,
    pub vol_dragging: bool,
}

impl Default for VideoPlayerState {
    fn default() -> Self {
        Self::new()
    }
}

impl VideoPlayerState {
    pub fn new() -> Self {
        Self {
            engine: None,
            snapshot: MpvSnapshot::default(),
            stream_url: String::new(),
            error: None,
            show_remaining: false,
            volume_popover_open: false,
            vol_btn_hovered: false,
            vol_popover_hovered: false,
            settings_menu: None,
            context_menu_pos: None,
            last_activity: Instant::now(),
            controls_hovered: false,
            last_click_at: None,
            caption_delay: 0.0,
            caption_pos: 0,
            last_sid: None,
            last_snapshot_poll: None,
            gpu_surface_was_ready: false,
            aspect_ratio: AspectRatioPreset::Default,
            osd_message: None,
            slider_bounds: Arc::new(Mutex::new(None)),
            scrubbing: false,
            scrub_ratio: None,
            hover_ratio: None,
            last_scrub_seek: None,
            seek_hold: None,
            vol_slider_bounds: Arc::new(Mutex::new(None)),
            vol_dragging: false,
        }
    }

    pub fn open_stream(
        &mut self,
        url: String,
        cookie_header: Option<&str>,
        audio_only: bool,
        caption_cfg: &CaptionStyleConfig,
        wayland_handles: Option<(usize, usize)>,
    ) {
        self.last_snapshot_poll = None;
        self.gpu_surface_was_ready = false;
        self.aspect_ratio = AspectRatioPreset::Default;
        self.osd_message = None;
        self.scrubbing = false;
        self.scrub_ratio = None;
        self.hover_ratio = None;
        self.last_scrub_seek = None;
        self.seek_hold = None;
        self.vol_dragging = false;
        self.engine = None;
        self.snapshot = MpvSnapshot::default();
        self.stream_url = url.clone();
        self.error = None;
        self.settings_menu = None;
        self.volume_popover_open = false;
        self.vol_btn_hovered = false;
        self.vol_popover_hovered = false;
        self.context_menu_pos = None;
        self.last_activity = Instant::now();

        match MpvEngine::new(audio_only, cookie_header, wayland_handles) {
            Ok(mut engine) => {
                engine.apply_caption_style(caption_cfg);
                if let Err(err) = engine.load_url(&url) {
                    self.error = Some(err);
                } else {
                    self.engine = Some(engine);
                }
            }
            Err(err) => {
                self.error = Some(err);
            }
        }
    }

    pub fn uses_gpu_subsurface(&self) -> bool {
        self.engine
            .as_ref()
            .is_some_and(|e| e.uses_gpu_subsurface())
    }

    pub fn is_gpu_surface_ready(&self) -> bool {
        self.engine
            .as_ref()
            .is_some_and(|e| e.is_gpu_surface_ready())
    }

    pub fn stop(&mut self) -> (Option<Arc<gpui::RenderImage>>, Option<MpvEngine>) {
        let evicted = self.engine.as_mut().and_then(|e| e.take_last_frame());
        let retiring = self.engine.take().and_then(|e| {
            if e.uses_gpu_subsurface() {
                e.set_paused(true);
                Some(e)
            } else {
                None
            }
        });
        self.last_snapshot_poll = None;
        self.gpu_surface_was_ready = false;
        self.aspect_ratio = AspectRatioPreset::Default;
        self.osd_message = None;
        self.snapshot = MpvSnapshot::default();
        self.settings_menu = None;
        self.context_menu_pos = None;
        (evicted, retiring)
    }

    /// Non-blocking frame + throttled metadata tick.
    /// Returns `(ui_needs_notify, evicted_gpu_frame)`.
    pub fn tick(&mut self, target_w: u32, target_h: u32) -> (bool, Option<Arc<gpui::RenderImage>>) {
        let Some(ref mut engine) = self.engine else {
            return (false, None);
        };
        let (new_frame, evicted) = engine.consume_ready_frame(target_w, target_h);
        let should_poll = self
            .last_snapshot_poll
            .map(|t| t.elapsed() >= Duration::from_millis(200))
            .unwrap_or(true);
        let mut changed = new_frame;
        let ready_now = engine.is_gpu_surface_ready();
        if ready_now != self.gpu_surface_was_ready {
            self.gpu_surface_was_ready = ready_now;
            changed = true;
        }
        if should_poll {
            self.snapshot = engine.poll_snapshot();
            if let Some(sid) = self.snapshot.active_sid {
                self.last_sid = Some(sid);
            }
            self.last_snapshot_poll = Some(Instant::now());
            changed = true;
        }
        (changed, evicted)
    }

    pub fn touch(&mut self) {
        self.last_activity = Instant::now();
    }

    pub fn controls_visible(&self) -> bool {
        self.snapshot.paused
            || self.snapshot.ended
            || self.snapshot.buffering
            || self.controls_hovered
            || self.volume_popover_open
            || self.settings_menu.is_some()
            || self.scrubbing
            || self.vol_dragging
            || self.last_activity.elapsed() < Duration::from_secs(3)
    }

    pub fn slider_ratio_for_x(&self, mouse_x: f32) -> Option<f32> {
        let (origin_x, width) = (*self.slider_bounds.lock().ok()?)?;
        if width <= 1.0 {
            return None;
        }
        Some(((mouse_x - origin_x) / width).clamp(0.0, 1.0))
    }

    pub fn vol_ratio_for_y(&self, mouse_y: f32) -> Option<f32> {
        let (origin_y, height) = (*self.vol_slider_bounds.lock().ok()?)?;
        if height <= 1.0 {
            return None;
        }
        // Top of track = 1.0, bottom of track = 0.0
        Some((1.0 - (mouse_y - origin_y) / height).clamp(0.0, 1.0))
    }

    pub fn sync_volume_popover(&mut self) {
        self.volume_popover_open =
            self.vol_btn_hovered || self.vol_popover_hovered || self.vol_dragging;
    }

    pub fn set_aspect_ratio(&mut self, preset: AspectRatioPreset) {
        self.aspect_ratio = preset;
        if let Some(ref engine) = self.engine {
            engine.set_aspect_ratio(preset);
        }
        self.osd_message = Some((format!("Aspect Ratio: {}", preset.label()), Instant::now()));
    }

    pub fn cycle_aspect_ratio(&mut self) -> AspectRatioPreset {
        let next = self.aspect_ratio.next();
        self.set_aspect_ratio(next);
        next
    }

    pub fn active_osd_text(&self) -> Option<&str> {
        self.osd_message.as_ref().and_then(|(msg, ts)| {
            if ts.elapsed() < Duration::from_millis(1600) {
                Some(msg.as_str())
            } else {
                None
            }
        })
    }

    pub fn toggle_captions(&mut self) {
        let Some(ref engine) = self.engine else {
            return;
        };
        if self.snapshot.active_sid.is_some() {
            self.last_sid = self.snapshot.active_sid;
            engine.set_subtitle_track(None);
        } else if let Some(sid) = self
            .last_sid
            .or_else(|| self.snapshot.subtitle_tracks.first().map(|t| t.id))
        {
            engine.set_subtitle_track(Some(sid));
        }
    }

    pub fn step_speed(&mut self, delta: i32) {
        let Some(ref engine) = self.engine else {
            return;
        };
        let cur = self.snapshot.speed;
        let idx = PLAYBACK_RATES
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                (*a - cur)
                    .abs()
                    .partial_cmp(&(*b - cur).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(i, _)| i)
            .unwrap_or(2);
        let next_idx = (idx as i32 + delta).clamp(0, (PLAYBACK_RATES.len() - 1) as i32) as usize;
        engine.set_speed(PLAYBACK_RATES[next_idx]);
    }
}

pub fn format_media_time(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "0:00".to_string();
    }
    let total = seconds.floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn render_video_player(
    app: &TeldriveApp,
    _window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let c = cx.hero_theme().colors;
    let entity = cx.entity().clone();
    let Some(preview) = app.preview.as_ref() else {
        return div().into_any_element();
    };
    let st = &preview.video;
    let snap = &st.snapshot;
    let visible = st.controls_visible();
    let is_fullscreen = preview.fullscreen;

    let glass_bg = gpui::hsla(0.0, 0.0, 0.06, 0.88);
    let glass_border = gpui::hsla(0.0, 0.0, 1.0, 0.14);
    let hover_bg = gpui::hsla(0.0, 0.0, 1.0, 0.14);
    let fg = gpui::hsla(0.0, 0.0, 0.98, 1.0);
    let muted = gpui::hsla(0.0, 0.0, 0.72, 1.0);
    let track_bg = gpui::hsla(0.0, 0.0, 1.0, 0.22);
    let buffer_bg = gpui::hsla(0.0, 0.0, 1.0, 0.42);

    let effective_time = if let Some(r) = st.scrub_ratio
        && snap.duration > 0.0
    {
        snap.duration * (r as f64)
    } else if let Some((held_t, at)) = st.seek_hold
        && at.elapsed() < Duration::from_millis(350)
    {
        held_t
    } else {
        snap.time_pos
    };

    let progress_pct = if snap.duration > 0.0 {
        (effective_time / snap.duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let buffer_pct = if snap.duration > 0.0 {
        (snap.buffered_end / snap.duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };

    let time_display = if st.show_remaining && snap.duration > 0.0 {
        format!(
            "-{} / {}",
            format_media_time((snap.duration - effective_time).max(0.0)),
            format_media_time(snap.duration)
        )
    } else {
        format!(
            "{} / {}",
            format_media_time(effective_time),
            format_media_time(snap.duration)
        )
    };

    let frame_opt = st.engine.as_ref().and_then(|e| e.current_frame());
    let vol_pct = if snap.muted {
        0.0
    } else {
        (snap.volume / 100.0).clamp(0.0, 1.0) as f32
    };

    let uses_gpu = st.uses_gpu_subsurface();
    let gpu_ready = st.is_gpu_surface_ready();

    // Main video stage
    let mut stage = div()
        .id("vjs-video-stage")
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .bg(if gpu_ready {
            gpui::transparent_black()
        } else {
            gpui::hsla(0.0, 0.0, 0.03, 1.0)
        })
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_move({
            let entity = entity.clone();
            move |ev: &MouseMoveEvent, _, cx| {
                entity.update(cx, |this, cx| {
                    if let Some(ref mut p) = this.preview {
                        let was_hidden = !p.video.controls_visible();
                        p.video.touch();
                        let mut changed = was_hidden;

                        if p.video.scrubbing {
                            if ev.pressed_button != Some(MouseButton::Left) {
                                p.video.scrubbing = false;
                                p.video.scrub_ratio = None;
                                changed = true;
                            } else if let Some(ratio) =
                                p.video.slider_ratio_for_x(f32::from(ev.position.x))
                            {
                                p.video.scrub_ratio = Some(ratio);
                                p.video.hover_ratio = Some(ratio);
                                let dur = p.video.snapshot.duration;
                                let due = p
                                    .video
                                    .last_scrub_seek
                                    .map(|t| t.elapsed() >= Duration::from_millis(55))
                                    .unwrap_or(true);
                                if dur > 0.0
                                    && due
                                    && let Some(ref engine) = p.video.engine
                                {
                                    engine.seek_absolute(dur * ratio as f64);
                                    p.video.last_scrub_seek = Some(Instant::now());
                                }
                                changed = true;
                            }
                        } else if p.video.vol_dragging {
                            if ev.pressed_button != Some(MouseButton::Left) {
                                p.video.vol_dragging = false;
                                p.video.sync_volume_popover();
                                changed = true;
                            } else if let Some(rel) =
                                p.video.vol_ratio_for_y(f32::from(ev.position.y))
                                && let Some(ref engine) = p.video.engine
                            {
                                let vol = (rel * 100.0) as f64;
                                engine.set_muted(false);
                                engine.set_volume(vol);
                                p.video.snapshot.muted = false;
                                p.video.snapshot.volume = vol;
                                changed = true;
                            }
                        }

                        if changed {
                            cx.notify();
                        }
                    }
                });
            }
        })
        .on_mouse_up(MouseButton::Left, {
            let entity = entity.clone();
            move |ev: &MouseUpEvent, _, cx| {
                entity.update(cx, |this, cx| {
                    if let Some(ref mut p) = this.preview {
                        let mut changed = false;
                        if p.video.scrubbing {
                            let ratio = p
                                .video
                                .slider_ratio_for_x(f32::from(ev.position.x))
                                .or(p.video.scrub_ratio);
                            let dur = p.video.snapshot.duration;
                            if let Some(r) = ratio
                                && dur > 0.0
                            {
                                let target = dur * r as f64;
                                if let Some(ref engine) = p.video.engine {
                                    engine.seek_absolute(target);
                                }
                                p.video.snapshot.time_pos = target;
                                p.video.seek_hold = Some((target, Instant::now()));
                            }
                            p.video.scrubbing = false;
                            p.video.scrub_ratio = None;
                            p.video.touch();
                            changed = true;
                        }
                        if p.video.vol_dragging {
                            p.video.vol_dragging = false;
                            p.video.sync_volume_popover();
                            p.video.touch();
                            changed = true;
                        }
                        if changed {
                            cx.notify();
                        }
                    }
                });
            }
        })
        .on_mouse_up_out(MouseButton::Left, {
            let entity = entity.clone();
            move |ev: &MouseUpEvent, _, cx| {
                entity.update(cx, |this, cx| {
                    if let Some(ref mut p) = this.preview {
                        let mut changed = false;
                        if p.video.scrubbing {
                            let ratio = p
                                .video
                                .slider_ratio_for_x(f32::from(ev.position.x))
                                .or(p.video.scrub_ratio);
                            let dur = p.video.snapshot.duration;
                            if let Some(r) = ratio
                                && dur > 0.0
                            {
                                let target = dur * r as f64;
                                if let Some(ref engine) = p.video.engine {
                                    engine.seek_absolute(target);
                                }
                                p.video.snapshot.time_pos = target;
                                p.video.seek_hold = Some((target, Instant::now()));
                            }
                            p.video.scrubbing = false;
                            p.video.scrub_ratio = None;
                            changed = true;
                        }
                        if p.video.vol_dragging {
                            p.video.vol_dragging = false;
                            p.video.sync_volume_popover();
                            changed = true;
                        }
                        if changed {
                            cx.notify();
                        }
                    }
                });
            }
        })
        .on_mouse_down(MouseButton::Left, {
            let entity = entity.clone();
            move |_: &MouseDownEvent, window, cx| {
                entity.update(cx, |this, cx| {
                    if let Some(ref mut p) = this.preview {
                        p.video.context_menu_pos = None;
                        if p.video.settings_menu.is_some() {
                            p.video.settings_menu = None;
                            cx.notify();
                            return;
                        }
                        let now = Instant::now();
                        let is_double = p
                            .video
                            .last_click_at
                            .map(|prev| now.duration_since(prev) < Duration::from_millis(300))
                            .unwrap_or(false);
                        p.video.last_click_at = Some(now);
                        p.video.touch();
                        if is_double {
                            p.fullscreen = !p.fullscreen;
                            this.preview_owned_fullscreen = p.fullscreen;
                            if window.is_fullscreen() != p.fullscreen {
                                window.toggle_fullscreen();
                            }
                        } else if let Some(ref engine) = p.video.engine {
                            if p.video.snapshot.ended {
                                engine.seek_absolute(0.0);
                                engine.set_paused(false);
                            } else {
                                engine.toggle_pause();
                            }
                        }
                        cx.notify();
                    }
                });
            }
        })
        .on_mouse_down(MouseButton::Right, {
            let entity = entity.clone();
            move |ev: &MouseDownEvent, _, cx| {
                entity.update(cx, |this, cx| {
                    if let Some(ref mut p) = this.preview {
                        p.video.settings_menu = None;
                        p.video.context_menu_pos =
                            Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                        cx.notify();
                    }
                });
            }
        });

    if uses_gpu {
        let entity_rect = entity.clone();
        stage = stage.child(
            gpui::canvas(
                move |bounds, window, cx| {
                    let scale = window.scale_factor();
                    let x = f32::from(bounds.origin.x).round() as i32;
                    let y = f32::from(bounds.origin.y).round() as i32;
                    let w = f32::from(bounds.size.width).round().max(64.0) as i32;
                    let h = f32::from(bounds.size.height).round().max(64.0) as i32;
                    entity_rect.read(cx).preview.as_ref().and_then(|p| {
                        p.video
                            .engine
                            .as_ref()
                            .map(|e| e.set_surface_rect(x, y, w, h, scale))
                    });
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        );
    }

    if let Some(rimg) = frame_opt {
        stage = stage.child(
            img(ImageSource::Render(rimg))
                .size_full()
                .object_fit(ObjectFit::Contain),
        );
    }

    // Center Buffering Indicator
    if snap.buffering && st.error.is_none() {
        stage = stage.child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .px(px(18.0))
                        .py(px(10.0))
                        .rounded_full()
                        .bg(glass_bg)
                        .border_1()
                        .border_color(glass_border)
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(icon_svg(icons::ARROWS_ROTATE_RIGHT, 16.0, c.accent))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(fg)
                                .child("Buffering…"),
                        ),
                ),
        );
    }

    // Brief VLC-style OSD pill (e.g. Aspect Ratio cycling via 'A')
    if let Some(osd_text) = st.active_osd_text() {
        stage = stage.child(
            div()
                .absolute()
                .top(px(68.0))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .px(px(16.0))
                        .py(px(8.0))
                        .rounded_full()
                        .bg(glass_bg)
                        .border_1()
                        .border_color(glass_border)
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .child(osd_text.to_string()),
                ),
        );
    }

    // Center Play button when paused (Video.js v10 center controls)
    if snap.paused && !snap.buffering && st.error.is_none() {
        stage = stage.child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .size(px(64.0))
                        .rounded_full()
                        .bg(gpui::hsla(0.0, 0.0, 0.08, 0.78))
                        .border_1()
                        .border_color(glass_border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon_svg(
                            if snap.ended {
                                icons::RESTART_ALT
                            } else {
                                icons::PLAY
                            },
                            26.0,
                            fg,
                        )),
                ),
        );
    }

    // Error Dialog overlay
    if let Some(ref err_msg) = st.error {
        stage = stage.child(
            div()
                .absolute()
                .inset_0()
                .bg(gpui::hsla(0.0, 0.0, 0.0, 0.72))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(440.0))
                        .p(px(20.0))
                        .rounded(px(16.0))
                        .bg(glass_bg)
                        .border_1()
                        .border_color(glass_border)
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(fg)
                                .child("Video Playback Error"),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(muted)
                                .child(err_msg.clone()),
                        ),
                ),
        );
    }

    // Bottom Video.js v10 Controls Bar
    if visible && st.error.is_none() {
        let slider_bounds_cell = st.slider_bounds.clone();
        let slider_active = st.scrubbing || st.hover_ratio.is_some();
        let track_h = if slider_active { 6.0 } else { 4.0 };
        let thumb_size = if slider_active { 14.0 } else { 12.0 };
        let thumb_top = (track_h - thumb_size) * 0.5;
        let thumb_half = thumb_size * 0.5;
        let preview_ratio = st.scrub_ratio.or(st.hover_ratio);

        let slider = div()
            .id("vjs-time-slider")
            .relative()
            .w_full()
            .h(px(22.0))
            .flex()
            .items_center()
            .cursor_pointer()
            .on_hover({
                let entity = entity.clone();
                move |hovered, _, cx| {
                    if !hovered {
                        entity.update(cx, |this, cx| {
                            if let Some(ref mut p) = this.preview
                                && !p.video.scrubbing
                                && p.video.hover_ratio.is_some()
                            {
                                p.video.hover_ratio = None;
                                cx.notify();
                            }
                        });
                    }
                }
            })
            .on_mouse_move({
                let entity = entity.clone();
                move |ev: &MouseMoveEvent, _, cx| {
                    entity.update(cx, |this, cx| {
                        if let Some(ref mut p) = this.preview
                            && !p.video.scrubbing
                            && let Some(ratio) =
                                p.video.slider_ratio_for_x(f32::from(ev.position.x))
                        {
                            p.video.hover_ratio = Some(ratio);
                            cx.notify();
                        }
                    });
                }
            })
            .on_mouse_down(MouseButton::Left, {
                let entity = entity.clone();
                move |ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    entity.update(cx, |this, cx| {
                        if let Some(ref mut p) = this.preview {
                            let dur = p.video.snapshot.duration;
                            if dur > 0.0
                                && let Some(ratio) =
                                    p.video.slider_ratio_for_x(f32::from(ev.position.x))
                            {
                                let target = dur * ratio as f64;
                                p.video.scrubbing = true;
                                p.video.scrub_ratio = Some(ratio);
                                p.video.hover_ratio = Some(ratio);
                                p.video.last_scrub_seek = Some(Instant::now());
                                p.video.snapshot.time_pos = target;
                                p.video.seek_hold = Some((target, Instant::now()));
                                if let Some(ref engine) = p.video.engine {
                                    engine.seek_absolute(target);
                                }
                                p.video.touch();
                                cx.notify();
                            }
                        }
                    });
                }
            })
            .child(
                gpui::canvas(
                    move |bounds, _, _| {
                        let x = f32::from(bounds.origin.x);
                        let w = f32::from(bounds.size.width).max(1.0);
                        if let Ok(mut g) = slider_bounds_cell.lock() {
                            *g = Some((x, w));
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .when_some(
                preview_ratio.filter(|_| snap.duration > 0.0),
                |el, r| {
                    let label = format_media_time(snap.duration * r as f64);
                    el.child(
                        div()
                            .absolute()
                            .top(px(-26.0))
                            .left(relative(r.clamp(0.04, 0.96)))
                            .ml(px(-24.0))
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(6.0))
                            .bg(gpui::hsla(0.0, 0.0, 0.05, 0.92))
                            .border_1()
                            .border_color(glass_border)
                            .text_size(px(11.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(fg)
                            .child(label),
                    )
                },
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(track_h))
                    .rounded_full()
                    .bg(track_bg)
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left_0()
                            .w(relative(buffer_pct))
                            .rounded_full()
                            .bg(buffer_bg),
                    )
                    .when_some(st.hover_ratio, |track, hr| {
                        track.child(
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .left_0()
                                .w(relative(hr))
                                .rounded_full()
                                .bg(gpui::hsla(0.0, 0.0, 1.0, 0.28)),
                        )
                    })
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left_0()
                            .w(relative(progress_pct))
                            .rounded_full()
                            .bg(c.accent),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(thumb_top))
                            .left(relative(progress_pct))
                            .ml(px(-thumb_half))
                            .size(px(thumb_size))
                            .rounded_full()
                            .bg(fg),
                    ),
            );

        let captions_active = snap.active_sid.is_some();
        let vol_bounds_cell = st.vol_slider_bounds.clone();
        let volume_popover = st.volume_popover_open.then(|| {
            div()
                .id("vjs-volume-popover-bridge")
                .absolute()
                .bottom(px(26.0))
                .left(px(0.0))
                .pb(px(12.0))
                .on_hover({
                    let entity = entity.clone();
                    move |hovered, _, cx| {
                        entity.update(cx, |this, cx| {
                            if let Some(ref mut p) = this.preview {
                                p.video.vol_popover_hovered = *hovered;
                                p.video.sync_volume_popover();
                                cx.notify();
                            }
                        });
                    }
                })
                .child(
                    div()
                        .id("vjs-volume-popover")
                        .occlude()
                        .w(px(36.0))
                        .h(px(110.0))
                        .py(px(10.0))
                        .rounded(px(12.0))
                        .bg(glass_bg)
                        .border_1()
                        .border_color(glass_border)
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                .on_mouse_down(MouseButton::Left, {
                    let entity = entity.clone();
                    move |ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        entity.update(cx, |this, cx| {
                            if let Some(ref mut p) = this.preview
                                && let Some(rel) =
                                    p.video.vol_ratio_for_y(f32::from(ev.position.y))
                                && let Some(ref engine) = p.video.engine
                            {
                                let vol = (rel * 100.0) as f64;
                                p.video.vol_dragging = true;
                                engine.set_muted(false);
                                engine.set_volume(vol);
                                p.video.snapshot.muted = false;
                                p.video.snapshot.volume = vol;
                                p.video.touch();
                                cx.notify();
                            }
                        });
                    }
                })
                .child(
                    div()
                        .relative()
                        .w(px(4.0))
                        .h(px(86.0))
                        .rounded_full()
                        .bg(track_bg)
                        .child(
                            gpui::canvas(
                                move |bounds, _, _| {
                                    let y = f32::from(bounds.origin.y);
                                    let h = f32::from(bounds.size.height).max(1.0);
                                    if let Ok(mut g) = vol_bounds_cell.lock() {
                                        *g = Some((y, h));
                                    }
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .inset_0(),
                        )
                        .child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left_0()
                                .right_0()
                                .h(relative(vol_pct))
                                .rounded_full()
                                .bg(c.accent),
                        )
                        .child(
                            div()
                                .absolute()
                                .bottom(relative(vol_pct))
                                .left(px(-4.0))
                                .mb(px(-6.0))
                                .size(px(12.0))
                                .rounded_full()
                                .bg(fg),
                        ),
                )
                )
        });

        let controls_bar = div()
            .id("vjs-controls-bar")
            .absolute()
            .bottom_0()
            .left_0()
            .right_0()
            .px(px(18.0))
            .pt(px(28.0))
            .pb(px(12.0))
            .bg(gpui::hsla(0.0, 0.0, 0.03, 0.84))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .on_hover({
                let entity = entity.clone();
                move |hovered, _, cx| {
                    entity.update(cx, |this, cx| {
                        if let Some(ref mut p) = this.preview {
                            p.video.controls_hovered = *hovered;
                            p.video.touch();
                            cx.notify();
                        }
                    });
                }
            })
            .child(slider)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        // Left cluster
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .child(vjs_icon_btn(
                                "vjs-play-btn",
                                if snap.ended {
                                    icons::RESTART_ALT
                                } else if snap.paused {
                                    icons::PLAY
                                } else {
                                    icons::PAUSE
                                },
                                fg,
                                hover_bg,
                                {
                                    let entity = entity.clone();
                                    let ended = snap.ended;
                                    move |_, _, cx| {
                                        entity.update(cx, |this, cx| {
                                            if let Some(ref mut p) = this.preview
                                                && let Some(ref engine) = p.video.engine
                                            {
                                                if ended {
                                                    engine.seek_absolute(0.0);
                                                    engine.set_paused(false);
                                                } else {
                                                    engine.toggle_pause();
                                                }
                                                p.video.touch();
                                                cx.notify();
                                            }
                                        });
                                    }
                                },
                            ))
                            .child(vjs_text_btn("vjs-seek-back", "-10s", fg, hover_bg, {
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        if let Some(ref mut p) = this.preview
                                            && let Some(ref engine) = p.video.engine
                                        {
                                            engine.seek_relative(-10.0);
                                            p.video.touch();
                                            cx.notify();
                                        }
                                    });
                                }
                            }))
                            .child(vjs_text_btn("vjs-seek-fwd", "+10s", fg, hover_bg, {
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        if let Some(ref mut p) = this.preview
                                            && let Some(ref engine) = p.video.engine
                                        {
                                            engine.seek_relative(10.0);
                                            p.video.touch();
                                            cx.notify();
                                        }
                                    });
                                }
                            }))
                            .child(
                                div()
                                    .id("vjs-vol-wrap")
                                    .relative()
                                    .on_hover({
                                        let entity = entity.clone();
                                        move |hovered, _, cx| {
                                            entity.update(cx, |this, cx| {
                                                if let Some(ref mut p) = this.preview {
                                                    p.video.vol_btn_hovered = *hovered;
                                                    p.video.sync_volume_popover();
                                                    cx.notify();
                                                }
                                            });
                                        }
                                    })
                                    .child(vjs_text_btn(
                                        "vjs-mute-btn",
                                        if snap.muted || snap.volume <= 0.1 {
                                            "Muted"
                                        } else {
                                            "Vol"
                                        },
                                        if snap.muted { muted } else { fg },
                                        hover_bg,
                                        {
                                            let entity = entity.clone();
                                            let is_muted = snap.muted;
                                            move |_, _, cx| {
                                                entity.update(cx, |this, cx| {
                                                    if let Some(ref mut p) = this.preview
                                                        && let Some(ref engine) = p.video.engine
                                                    {
                                                        engine.set_muted(!is_muted);
                                                        p.video.touch();
                                                        cx.notify();
                                                    }
                                                });
                                            }
                                        },
                                    ))
                                    .when_some(volume_popover, |d, pop| d.child(pop)),
                            )
                            .child(
                                div()
                                    .id("vjs-time-value")
                                    .px(px(8.0))
                                    .h(px(30.0))
                                    .rounded(px(8.0))
                                    .flex()
                                    .items_center()
                                    .text_size(px(12.0))
                                    .text_color(fg)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_click({
                                        let entity = entity.clone();
                                        move |_, _, cx| {
                                            entity.update(cx, |this, cx| {
                                                if let Some(ref mut p) = this.preview {
                                                    p.video.show_remaining =
                                                        !p.video.show_remaining;
                                                    cx.notify();
                                                }
                                            });
                                        }
                                    })
                                    .child(time_display),
                            ),
                    )
                    .child(
                        // Right cluster
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .child(vjs_text_btn(
                                "vjs-cc-btn",
                                "CC",
                                if captions_active { c.accent } else { fg },
                                hover_bg,
                                {
                                    let entity = entity.clone();
                                    move |_, _, cx| {
                                        entity.update(cx, |this, cx| {
                                            if let Some(ref mut p) = this.preview {
                                                p.video.toggle_captions();
                                                p.video.touch();
                                                cx.notify();
                                            }
                                        });
                                    }
                                },
                            ))
                            .child(vjs_icon_btn(
                                "vjs-settings-btn",
                                icons::GEAR,
                                if st.settings_menu.is_some() {
                                    c.accent
                                } else {
                                    fg
                                },
                                hover_bg,
                                {
                                    let entity = entity.clone();
                                    move |_, _, cx| {
                                        entity.update(cx, |this, cx| {
                                            if let Some(ref mut p) = this.preview {
                                                p.video.settings_menu =
                                                    if p.video.settings_menu.is_some() {
                                                        None
                                                    } else {
                                                        Some(SettingsSubmenu::Root)
                                                    };
                                                p.video.touch();
                                                cx.notify();
                                            }
                                        });
                                    }
                                },
                            ))
                            .child(vjs_icon_btn(
                                "vjs-fullscreen-btn",
                                if is_fullscreen {
                                    icons::CHEVRONS_COLLAPSE_UP_RIGHT
                                } else {
                                    icons::CHEVRONS_EXPAND_UP_RIGHT
                                },
                                fg,
                                hover_bg,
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
                            )),
                    ),
            );

        stage = stage.child(controls_bar);
    }

    // Settings Popover Menu (Audio / Speed / Subtitles / Caption Styles)
    if let Some(submenu) = st.settings_menu {
        stage = stage.child(render_settings_popover(
            app,
            submenu,
            glass_bg,
            glass_border,
            hover_bg,
            fg,
            muted,
            c.accent,
            cx,
        ));
    }

    // Right-click ContextMenu
    if let Some((mx, my)) = st.context_menu_pos {
        stage = stage.child(
            div()
                .id("vjs-context-menu")
                .absolute()
                .left(px((mx - 12.0).max(12.0)))
                .top(px((my - 56.0).max(12.0)))
                .w(px(196.0))
                .p(px(6.0))
                .rounded(px(12.0))
                .bg(glass_bg)
                .border_1()
                .border_color(glass_border)
                .flex()
                .flex_col()
                .gap(px(2.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(menu_row(
                    "ctx-play",
                    if snap.paused { "Play" } else { "Pause" },
                    None,
                    false,
                    fg,
                    muted,
                    hover_bg,
                    c.accent,
                    {
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    if let Some(ref engine) = p.video.engine {
                                        engine.toggle_pause();
                                    }
                                    p.video.context_menu_pos = None;
                                    cx.notify();
                                }
                            });
                        }
                    },
                ))
                .child(menu_row(
                    "ctx-loop",
                    "Loop",
                    None,
                    snap.looping,
                    fg,
                    muted,
                    hover_bg,
                    c.accent,
                    {
                        let entity = entity.clone();
                        let next_loop = !snap.looping;
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    if let Some(ref engine) = p.video.engine {
                                        engine.set_loop(next_loop);
                                    }
                                    p.video.context_menu_pos = None;
                                    cx.notify();
                                }
                            });
                        }
                    },
                ))
                .child(menu_row(
                    "ctx-mute",
                    if snap.muted { "Unmute" } else { "Mute" },
                    None,
                    false,
                    fg,
                    muted,
                    hover_bg,
                    c.accent,
                    {
                        let entity = entity.clone();
                        let next_mute = !snap.muted;
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    if let Some(ref engine) = p.video.engine {
                                        engine.set_muted(next_mute);
                                    }
                                    p.video.context_menu_pos = None;
                                    cx.notify();
                                }
                            });
                        }
                    },
                ))
                .child(menu_row(
                    "ctx-copy-url",
                    "Copy stream URL",
                    None,
                    false,
                    fg,
                    muted,
                    hover_bg,
                    c.accent,
                    {
                        let entity = entity.clone();
                        let url = st.stream_url.clone();
                        move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    p.video.context_menu_pos = None;
                                }
                                this.set_toast("Stream URL copied", cx);
                            });
                        }
                    },
                )),
        );
    }

    stage.into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_settings_popover(
    app: &TeldriveApp,
    submenu: SettingsSubmenu,
    glass_bg: gpui::Hsla,
    glass_border: gpui::Hsla,
    hover_bg: gpui::Hsla,
    fg: gpui::Hsla,
    muted: gpui::Hsla,
    accent: gpui::Hsla,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let entity = cx.entity().clone();
    let Some(preview) = app.preview.as_ref() else {
        return div().into_any_element();
    };
    let st = &preview.video;
    let snap = &st.snapshot;

    let mut panel = div()
        .id("vjs-settings-popover")
        .absolute()
        .bottom(px(74.0))
        .right(px(18.0))
        .w(px(252.0))
        .p(px(8.0))
        .rounded(px(14.0))
        .bg(glass_bg)
        .border_1()
        .border_color(glass_border)
        .flex()
        .flex_col()
        .gap(px(2.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

    match submenu {
        SettingsSubmenu::Root => {
            let speed_label = format!("{:.2}×", snap.speed)
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string()
                + "×";
            let audio_label = snap
                .audio_tracks
                .iter()
                .find(|t| t.selected)
                .map(|t| t.label.clone())
                .unwrap_or_else(|| "Default".to_string());
            let sub_label = snap
                .subtitle_tracks
                .iter()
                .find(|t| t.selected)
                .map(|t| t.label.clone())
                .unwrap_or_else(|| "Off".to_string());

            panel = panel
                .child(menu_row(
                    "vjs-menu-audio",
                    "Audio",
                    Some(audio_label),
                    false,
                    fg,
                    muted,
                    hover_bg,
                    accent,
                    {
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    p.video.settings_menu = Some(SettingsSubmenu::Audio);
                                    cx.notify();
                                }
                            });
                        }
                    },
                ))
                .child(menu_row(
                    "vjs-menu-speed",
                    "Speed",
                    Some(speed_label),
                    false,
                    fg,
                    muted,
                    hover_bg,
                    accent,
                    {
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    p.video.settings_menu = Some(SettingsSubmenu::Speed);
                                    cx.notify();
                                }
                            });
                        }
                    },
                ))
                .child(menu_row(
                    "vjs-menu-aspect",
                    "Aspect Ratio",
                    Some(st.aspect_ratio.label().to_string()),
                    false,
                    fg,
                    muted,
                    hover_bg,
                    accent,
                    {
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    p.video.settings_menu = Some(SettingsSubmenu::AspectRatio);
                                    cx.notify();
                                }
                            });
                        }
                    },
                ))
                .child(menu_row(
                    "vjs-menu-subs",
                    "Subtitles",
                    Some(sub_label),
                    false,
                    fg,
                    muted,
                    hover_bg,
                    accent,
                    {
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    p.video.settings_menu = Some(SettingsSubmenu::Subtitles);
                                    cx.notify();
                                }
                            });
                        }
                    },
                ))
                .child(menu_row(
                    "vjs-menu-capstyle",
                    "Caption Style",
                    Some(app.pref_caption_font_size.to_string()),
                    false,
                    fg,
                    muted,
                    hover_bg,
                    accent,
                    {
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    p.video.settings_menu = Some(SettingsSubmenu::CaptionStyle);
                                    cx.notify();
                                }
                            });
                        }
                    },
                ));
        }
        SettingsSubmenu::Speed => {
            panel = panel.child(submenu_header("Speed", fg, hover_bg, entity.clone()));
            for (idx, &rate) in PLAYBACK_RATES.iter().enumerate() {
                let active = (snap.speed - rate).abs() < 0.01;
                let label = if (rate - 1.0).abs() < 0.01 {
                    "Normal (1×)".to_string()
                } else {
                    format!("{rate}×")
                };
                panel = panel.child(menu_row(
                    SharedString::from(format!("vjs-rate-{idx}")),
                    label,
                    None,
                    active,
                    fg,
                    muted,
                    hover_bg,
                    accent,
                    {
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview
                                    && let Some(ref engine) = p.video.engine
                                {
                                    engine.set_speed(rate);
                                    p.video.settings_menu = Some(SettingsSubmenu::Root);
                                    cx.notify();
                                }
                            });
                        }
                    },
                ));
            }
        }
        SettingsSubmenu::AspectRatio => {
            panel = panel.child(submenu_header("Aspect Ratio", fg, hover_bg, entity.clone()));
            for (idx, &preset) in AspectRatioPreset::ALL.iter().enumerate() {
                let active = st.aspect_ratio == preset;
                panel = panel.child(menu_row(
                    SharedString::from(format!("vjs-aspect-{idx}")),
                    preset.label(),
                    None,
                    active,
                    fg,
                    muted,
                    hover_bg,
                    accent,
                    {
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    p.video.set_aspect_ratio(preset);
                                    p.video.settings_menu = Some(SettingsSubmenu::Root);
                                    cx.notify();
                                }
                            });
                        }
                    },
                ));
            }
        }
        SettingsSubmenu::Audio => {
            panel = panel.child(submenu_header("Audio Tracks", fg, hover_bg, entity.clone()));
            if snap.audio_tracks.is_empty() {
                panel = panel.child(
                    div()
                        .px(px(10.0))
                        .py(px(8.0))
                        .text_size(px(12.0))
                        .text_color(muted)
                        .child("No audio tracks detected"),
                );
            } else {
                for (idx, tr) in snap.audio_tracks.iter().enumerate() {
                    let tid = tr.id;
                    panel = panel.child(menu_row(
                        SharedString::from(format!("vjs-aid-{idx}")),
                        tr.label.clone(),
                        None,
                        tr.selected,
                        fg,
                        muted,
                        hover_bg,
                        accent,
                        {
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    if let Some(ref mut p) = this.preview
                                        && let Some(ref engine) = p.video.engine
                                    {
                                        engine.set_audio_track(tid);
                                        p.video.settings_menu = Some(SettingsSubmenu::Root);
                                        cx.notify();
                                    }
                                });
                            }
                        },
                    ));
                }
            }
        }
        SettingsSubmenu::Subtitles => {
            panel = panel.child(submenu_header("Subtitles", fg, hover_bg, entity.clone()));
            panel = panel.child(menu_row(
                "vjs-sid-off",
                "Off",
                None,
                snap.active_sid.is_none(),
                fg,
                muted,
                hover_bg,
                accent,
                {
                    let entity = entity.clone();
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            if let Some(ref mut p) = this.preview
                                && let Some(ref engine) = p.video.engine
                            {
                                engine.set_subtitle_track(None);
                                p.video.settings_menu = Some(SettingsSubmenu::Root);
                                cx.notify();
                            }
                        });
                    }
                },
            ));
            for (idx, tr) in snap.subtitle_tracks.iter().enumerate() {
                let tid = tr.id;
                panel = panel.child(menu_row(
                    SharedString::from(format!("vjs-sid-{idx}")),
                    tr.label.clone(),
                    None,
                    tr.selected,
                    fg,
                    muted,
                    hover_bg,
                    accent,
                    {
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview
                                    && let Some(ref engine) = p.video.engine
                                {
                                    engine.set_subtitle_track(Some(tid));
                                    p.video.settings_menu = Some(SettingsSubmenu::Root);
                                    cx.notify();
                                }
                            });
                        }
                    },
                ));
            }
        }
        SettingsSubmenu::CaptionStyle => {
            panel = panel.child(submenu_header(
                "Caption Style",
                fg,
                hover_bg,
                entity.clone(),
            ));
            for size in ["small", "medium", "large"] {
                let active = app.pref_caption_font_size == size;
                panel = panel.child(menu_row(
                    SharedString::from(format!("vjs-cap-sz-{size}")),
                    format!("Size: {size}"),
                    None,
                    active,
                    fg,
                    muted,
                    hover_bg,
                    accent,
                    {
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                this.pref_caption_font_size = size;
                                this.sync_mpv_caption_style();
                                cx.notify();
                            });
                        }
                    },
                ));
            }
            for edge in ["none", "shadow", "outline"] {
                let active = app.pref_caption_edge_style == edge;
                panel = panel.child(menu_row(
                    SharedString::from(format!("vjs-cap-edge-{edge}")),
                    format!("Edge: {edge}"),
                    None,
                    active,
                    fg,
                    muted,
                    hover_bg,
                    accent,
                    {
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                this.pref_caption_edge_style = edge;
                                this.sync_mpv_caption_style();
                                cx.notify();
                            });
                        }
                    },
                ));
            }
        }
    }

    panel.into_any_element()
}

fn submenu_header(
    title: &'static str,
    fg: gpui::Hsla,
    hover_bg: gpui::Hsla,
    entity: gpui::Entity<TeldriveApp>,
) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("vjs-back-{title}")))
        .h(px(32.0))
        .px(px(8.0))
        .mb(px(4.0))
        .rounded(px(8.0))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_, _, cx| {
            entity.update(cx, |this, cx| {
                if let Some(ref mut p) = this.preview {
                    p.video.settings_menu = Some(SettingsSubmenu::Root);
                    cx.notify();
                }
            });
        })
        .child(icon_svg(icons::CHEVRON_LEFT, 13.0, fg))
        .child(
            div()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(fg)
                .child(title),
        )
}

#[allow(clippy::too_many_arguments)]
fn menu_row(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    trailing: Option<String>,
    checked: bool,
    fg: gpui::Hsla,
    muted: gpui::Hsla,
    hover_bg: gpui::Hsla,
    accent: gpui::Hsla,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .h(px(32.0))
        .px(px(10.0))
        .rounded(px(8.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .on_click(on_click)
        .child(
            div()
                .text_size(px(12.5))
                .text_color(if checked { accent } else { fg })
                .truncate()
                .child(label.into()),
        )
        .when(checked, |d| d.child(icon_svg(icons::CHECK, 13.0, accent)))
        .when(!checked && trailing.is_some(), |d| {
            d.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(muted)
                            .truncate()
                            .child(trailing.unwrap_or_default()),
                    )
                    .child(icon_svg(icons::CHEVRON_RIGHT, 11.0, muted)),
            )
        })
}

fn vjs_icon_btn(
    id: &'static str,
    icon: &'static str,
    fg: gpui::Hsla,
    hover_bg: gpui::Hsla,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .size(px(32.0))
        .rounded(px(8.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .on_click(on_click)
        .child(icon_svg(icon, 16.0, fg))
}

fn vjs_text_btn(
    id: &'static str,
    label: &'static str,
    fg: gpui::Hsla,
    hover_bg: gpui::Hsla,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px(px(8.0))
        .h(px(32.0))
        .rounded(px(8.0))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .on_click(on_click)
        .child(label)
}
