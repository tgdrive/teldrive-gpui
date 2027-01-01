//! Native PDF reader powered by `pdfcraft-render` with a custom GPUI UI
//! matching `teldrive/ui/src/components/viewers/pdfjs-reader.tsx`.
//!
//! Architecture:
//! - Powered directly by `pdfcraft_render::RenderPool` (shared parsed PDF across
//!   a bounded worker pool, strict priority queue via `set_queue`, and automatic
//!   in-flight cancellation of obsolete renders on fast scroll/zoom).
//! - Progressive instant rendering: visible pages get an immediate fast preview
//!   pass + parallel full-res pass, plus predictive prefetch of adjacent pages
//!   so scrolling feels instant with minimal CPU/RAM.
//! - Byte-budgeted distance+LRU texture cache (96 MiB pages, 16 MiB thumbnails)
//!   and adaptive zero-idle-CPU background draining.
//! - Exact 1:1 physical device-pixel alignment (snapped origin + snapped size +
//!   `ObjectFit::Fill`) so GPUI's linear texture sampler evaluates lossless 1:1
//!   even under Wayland fractional scaling (e.g. 1.25x on Niri).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    AnyElement, Context, Entity, Focusable as _, FontWeight, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement, RenderImage, ScrollDelta, ScrollEvent, ScrollHandle,
    StatefulInteractiveElement as _, Styled, StyledImage as _, Window, div, img, point,
    prelude::FluentBuilder as _, px,
};
use gpui_base::{Scrollbar, ScrollbarAxis, ScrollbarMode, ScrollbarStyles};
use heroui_components::{ActiveHeroTheme as _, Button, HeroSize, Input, InputState, Sizable as _};
use pdfcraft_render::{
    DocInfo, OpenError, OutlineItem, PageRenderer, PageText, Pixels, ReadingColors, ReadingParams,
    RenderConfig, RenderPool, RenderRequest, RequestKind, device_pixels, effective_scale,
};
use smallvec::smallvec;

use crate::TeldriveApp;
use crate::assets::{icon_svg, icons};

const MAX_PAGE_CACHE_BYTES: usize = 96 * 1024 * 1024;
const MAX_THUMB_CACHE_BYTES: usize = 16 * 1024 * 1024;
const MAX_FALLBACK_PAGES: usize = 16;
const MAX_SEARCH_PAGES: usize = 250;
const PDF_PT_TO_CSS_PX: f32 = 96.0 / 72.0;
const PAGE_GAP_PX: f32 = 16.0;
const CANVAS_PAD_Y: f32 = 24.0;

const TAG_KIND_FULL: u16 = 1;
const TAG_KIND_PREVIEW: u16 = 2;
const TAG_KIND_THUMB: u16 = 3;

#[inline]
fn encode_tag(generation: u32, rotation_deg: u16, kind: u16) -> u64 {
    ((generation as u64) << 32) | ((rotation_deg as u64) << 16) | (kind as u64)
}

#[inline]
fn decode_tag(tag: u64) -> (u32, u16, u16) {
    let generation = (tag >> 32) as u32;
    let rotation_deg = ((tag >> 16) & 0xFFFF) as u16;
    let kind = (tag & 0xFFFF) as u16;
    (generation, rotation_deg, kind)
}

#[inline]
fn snap_to_device_px(css_px: f32, scale_factor: f32) -> f32 {
    let sf = scale_factor.max(0.5);
    (css_px * sf).round() / sf
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum PdfReadingMode {
    #[default]
    Original,
    BlackOnWhite,
    WhiteOnBlack,
    YellowOnBlack,
    GreenOnBlack,
    Sepia,
}

impl PdfReadingMode {
    pub const ALL: [Self; 6] = [
        Self::Original,
        Self::BlackOnWhite,
        Self::WhiteOnBlack,
        Self::YellowOnBlack,
        Self::GreenOnBlack,
        Self::Sepia,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::BlackOnWhite => "B/W",
            Self::WhiteOnBlack => "W/B",
            Self::YellowOnBlack => "Amber",
            Self::GreenOnBlack => "Green",
            Self::Sepia => "Sepia",
        }
    }

    pub fn to_reading_colors(self) -> ReadingColors {
        match self {
            Self::Original => ReadingColors::default(),
            Self::BlackOnWhite => ReadingColors::BLACK_ON_WHITE,
            Self::WhiteOnBlack => ReadingColors::WHITE_ON_BLACK,
            Self::YellowOnBlack => ReadingColors::YELLOW_ON_BLACK,
            Self::GreenOnBlack => ReadingColors::GREEN_ON_BLACK,
            Self::Sepia => ReadingColors {
                params: Some(ReadingParams {
                    text: [0x3b, 0x2f, 0x1e],
                    background: [0xf4, 0xec, 0xd8],
                    only_black: false,
                    line_art: true,
                }),
            },
        }
    }

    pub fn canvas_backdrop(self) -> gpui::Hsla {
        match self {
            Self::Original => gpui::hsla(0.62, 0.08, 0.09, 1.0),
            Self::BlackOnWhite => gpui::hsla(0.60, 0.04, 0.14, 1.0),
            Self::WhiteOnBlack => gpui::hsla(0.0, 0.0, 0.03, 1.0),
            Self::YellowOnBlack => gpui::hsla(0.12, 0.18, 0.05, 1.0),
            Self::GreenOnBlack => gpui::hsla(0.36, 0.18, 0.05, 1.0),
            Self::Sepia => gpui::hsla(0.11, 0.22, 0.14, 1.0),
        }
    }

    pub fn paper_bg(self) -> gpui::Hsla {
        match self {
            Self::Original | Self::BlackOnWhite => gpui::hsla(0.0, 0.0, 0.98, 1.0),
            Self::WhiteOnBlack => gpui::hsla(0.0, 0.0, 0.08, 1.0),
            Self::YellowOnBlack => gpui::hsla(0.12, 0.15, 0.08, 1.0),
            Self::GreenOnBlack => gpui::hsla(0.36, 0.15, 0.08, 1.0),
            Self::Sepia => gpui::hsla(0.12, 0.45, 0.90, 1.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfSidebarTab {
    Outline,
    Thumbnails,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct PageCacheKey {
    page: usize,
    scale_q100: u32,
    rotation_deg: u16,
    mode: PdfReadingMode,
}

#[derive(Clone)]
struct CachedPage {
    seq: u64,
    width: u32,
    height: u32,
    bytes: usize,
    image: Arc<RenderImage>,
}

#[derive(Clone)]
struct CachedThumb {
    seq: u64,
    bytes: usize,
    image: Arc<RenderImage>,
}

enum PageRenderSlot {
    Exact {
        width: u32,
        height: u32,
        image: Arc<RenderImage>,
    },
    Fallback(Arc<RenderImage>),
    Loading,
}

struct PdfSharedCache {
    generation: u32,
    mode: PdfReadingMode,
    pages: HashMap<PageCacheKey, CachedPage>,
    total_page_bytes: usize,
    /// Most recent rendered image (preview or prior zoom) for `(page, rotation, mode)`,
    /// shown immediately while the crisp full-res render completes in parallel.
    fallback_pages: HashMap<(usize, u16, PdfReadingMode), (u64, Arc<RenderImage>)>,
    thumbs: HashMap<(usize, PdfReadingMode, u32), CachedThumb>,
    total_thumb_bytes: usize,
    text: HashMap<usize, Arc<PageText>>,
    last_queue: Vec<RenderRequest>,
    seq: u64,
    dirty: Arc<AtomicBool>,
    has_work: Arc<AtomicBool>,
    notifier_started: bool,
}

impl Default for PdfSharedCache {
    fn default() -> Self {
        Self {
            generation: 0,
            mode: PdfReadingMode::Original,
            pages: HashMap::new(),
            total_page_bytes: 0,
            fallback_pages: HashMap::new(),
            thumbs: HashMap::new(),
            total_thumb_bytes: 0,
            text: HashMap::new(),
            last_queue: Vec::new(),
            seq: 0,
            dirty: Arc::new(AtomicBool::new(false)),
            has_work: Arc::new(AtomicBool::new(false)),
            notifier_started: false,
        }
    }
}

impl PdfSharedCache {
    fn evict_pages_if_needed(&mut self, anchor_page: usize) {
        while self.total_page_bytes > MAX_PAGE_CACHE_BYTES && self.pages.len() > 2 {
            let victim = self
                .pages
                .iter()
                .max_by_key(|(k, v)| (k.page.abs_diff(anchor_page), u64::MAX - v.seq))
                .map(|(k, _)| *k);
            if let Some(key) = victim {
                if let Some(removed) = self.pages.remove(&key) {
                    self.total_page_bytes = self.total_page_bytes.saturating_sub(removed.bytes);
                }
            } else {
                break;
            }
        }
    }

    fn evict_thumbs_if_needed(&mut self, anchor_page: usize) {
        while self.total_thumb_bytes > MAX_THUMB_CACHE_BYTES && self.thumbs.len() > 4 {
            let victim = self
                .thumbs
                .iter()
                .max_by_key(|(k, v)| (k.0.abs_diff(anchor_page), u64::MAX - v.seq))
                .map(|(k, _)| *k);
            if let Some(key) = victim {
                if let Some(removed) = self.thumbs.remove(&key) {
                    self.total_thumb_bytes = self.total_thumb_bytes.saturating_sub(removed.bytes);
                }
            } else {
                break;
            }
        }
    }

    fn insert_fallback(&mut self, key: (usize, u16, PdfReadingMode), image: Arc<RenderImage>) {
        self.seq += 1;
        let seq = self.seq;
        if self.fallback_pages.len() >= MAX_FALLBACK_PAGES
            && !self.fallback_pages.contains_key(&key)
            && let Some(oldest) = self
                .fallback_pages
                .iter()
                .min_by_key(|(_, (s, _))| *s)
                .map(|(k, _)| *k)
        {
            self.fallback_pages.remove(&oldest);
        }
        self.fallback_pages.insert(key, (seq, image));
    }
}

fn pool_thread_count() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        .clamp(2, 4)
}

/// Drain all ready pages from `RenderPool` and convert pixels off the UI thread.
fn drain_pool_results(
    pool_slot: &Arc<Mutex<Option<RenderPool>>>,
    shared: &Arc<Mutex<PdfSharedCache>>,
    anchor_page: usize,
) -> bool {
    let mut completed = Vec::new();
    if let Ok(guard) = pool_slot.lock()
        && let Some(ref pool) = *guard
    {
        while let Some(res) = pool.try_recv() {
            completed.push(res);
        }
    }
    if completed.is_empty() {
        return false;
    }

    let mut any_inserted = false;
    for res in completed {
        if res.error.is_some() || res.width == 0 || res.height == 0 {
            continue;
        }
        let (gen_tag, rotation_deg, kind_tag) = decode_tag(res.request.tag);
        let cur_gen_mode = shared.lock().ok().map(|g| (g.generation, g.mode));
        let Some((active_gen, active_mode)) = cur_gen_mode else {
            continue;
        };
        if gen_tag != active_gen {
            continue;
        }

        let rot = if kind_tag == TAG_KIND_THUMB {
            0
        } else {
            rotation_deg
        };
        let Some((w, h, img_arc)) = pixels_to_render_image(res.width, res.height, res.rgba, rot)
        else {
            continue;
        };
        let byte_len = (w as usize).saturating_mul(h as usize).saturating_mul(4);

        if let Ok(mut g) = shared.lock() {
            if g.generation != gen_tag {
                continue;
            }
            let scale_q100 = (res.request.scale * 100.0).round() as u32;
            match kind_tag {
                TAG_KIND_FULL => {
                    let key = PageCacheKey {
                        page: res.request.page,
                        scale_q100,
                        rotation_deg,
                        mode: active_mode,
                    };
                    g.seq += 1;
                    let seq = g.seq;
                    if let Some(prev) = g.pages.insert(
                        key,
                        CachedPage {
                            seq,
                            width: w,
                            height: h,
                            bytes: byte_len,
                            image: img_arc.clone(),
                        },
                    ) {
                        g.total_page_bytes = g.total_page_bytes.saturating_sub(prev.bytes);
                    }
                    g.total_page_bytes = g.total_page_bytes.saturating_add(byte_len);
                    g.insert_fallback((key.page, key.rotation_deg, key.mode), img_arc);
                    g.evict_pages_if_needed(anchor_page);
                    any_inserted = true;
                }
                TAG_KIND_PREVIEW => {
                    g.insert_fallback((res.request.page, rotation_deg, active_mode), img_arc);
                    any_inserted = true;
                }
                TAG_KIND_THUMB => {
                    let tkey = (res.request.page, active_mode, scale_q100);
                    g.seq += 1;
                    let seq = g.seq;
                    if let Some(prev) = g.thumbs.insert(
                        tkey,
                        CachedThumb {
                            seq,
                            bytes: byte_len,
                            image: img_arc,
                        },
                    ) {
                        g.total_thumb_bytes = g.total_thumb_bytes.saturating_sub(prev.bytes);
                    }
                    g.total_thumb_bytes = g.total_thumb_bytes.saturating_add(byte_len);
                    g.evict_thumbs_if_needed(anchor_page);
                    any_inserted = true;
                }
                _ => {}
            }
        }
    }

    if any_inserted && let Ok(g) = shared.lock() {
        g.dirty.store(true, Ordering::Release);
    }
    any_inserted
}

pub struct PdfViewerState {
    pub bytes: Option<Arc<Vec<u8>>>,
    pub doc_info: Option<DocInfo>,
    pub password: Option<Arc<str>>,
    pub needs_password: bool,
    pub password_error: Option<String>,
    pub error: Option<String>,
    pub current_page: usize,
    /// Live visible page updated during continuous scrolling (readable from `&self`).
    visible_page: Arc<AtomicUsize>,
    /// Last observed window scale factor (stored as `scale_factor.to_bits()`) for pre-warming.
    last_scale_bits: AtomicU32,
    pub zoom: f32,
    pub rotation_deg: u16,
    pub reading_mode: PdfReadingMode,
    pub sidebar_tab: Option<PdfSidebarTab>,
    pub expanded_outline: HashSet<Vec<usize>>,
    pub find_open: bool,
    pub find_query: String,
    /// `(page_index, hit_count_on_page)`
    pub find_matches: Vec<(usize, usize)>,
    pub find_cursor: usize,
    pub canvas_scroll: ScrollHandle,
    pub sidebar_scroll: ScrollHandle,
    shared: Arc<Mutex<PdfSharedCache>>,
    pool: Arc<Mutex<Option<RenderPool>>>,
}

impl Default for PdfViewerState {
    fn default() -> Self {
        Self {
            bytes: None,
            doc_info: None,
            password: None,
            needs_password: false,
            password_error: None,
            error: None,
            current_page: 0,
            visible_page: Arc::new(AtomicUsize::new(0)),
            last_scale_bits: AtomicU32::new(1.25f32.to_bits()),
            zoom: 1.0,
            rotation_deg: 0,
            reading_mode: PdfReadingMode::Original,
            sidebar_tab: None,
            expanded_outline: HashSet::new(),
            find_open: false,
            find_query: String::new(),
            find_matches: Vec::new(),
            find_cursor: 0,
            canvas_scroll: ScrollHandle::new(),
            sidebar_scroll: ScrollHandle::new(),
            shared: Arc::new(Mutex::new(PdfSharedCache::default())),
            pool: Arc::new(Mutex::new(None)),
        }
    }
}

impl PdfViewerState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load_bytes(&mut self, bytes: Vec<u8>) {
        self.bytes = Some(Arc::new(bytes));
        self.password = None;
        self.needs_password = false;
        self.password_error = None;
        self.error = None;
        self.current_page = 0;
        self.visible_page.store(0, Ordering::Relaxed);
        self.rotation_deg = 0;
        self.expanded_outline.clear();
        self.find_query.clear();
        self.find_matches.clear();
        self.find_cursor = 0;
        self.reset_canvas_scroll();
        self.open_document(None);
    }

    pub fn unlock_with_password(&mut self, password: String) {
        if password.is_empty() {
            self.password_error = Some("Enter a password to unlock this document.".to_string());
            return;
        }
        self.open_document(Some(Arc::from(password.as_str())));
    }

    fn open_document(&mut self, password: Option<Arc<str>>) {
        let Some(bytes) = self.bytes.clone() else {
            return;
        };
        match pdfcraft_render::inspect(bytes.clone(), password.as_deref()) {
            Ok(info) => {
                let start_page = info
                    .open_dest
                    .as_ref()
                    .map(|(p, _)| *p)
                    .unwrap_or(0)
                    .min(info.pages.len().saturating_sub(1));
                let has_outline = !info.outline.is_empty();
                self.expanded_outline.clear();
                seed_expanded_outline(&info.outline, &mut Vec::new(), &mut self.expanded_outline);
                self.doc_info = Some(info);
                self.password = password;
                self.needs_password = false;
                self.password_error = None;
                self.error = None;
                self.current_page = start_page;
                self.visible_page.store(start_page, Ordering::Relaxed);
                self.sidebar_tab = if has_outline {
                    Some(PdfSidebarTab::Outline)
                } else {
                    None
                };
                self.rebuild_renderer();
                self.scroll_to_page(start_page);
            }
            Err(OpenError::NeedsPassword) => {
                self.needs_password = true;
                self.password_error = None;
                self.error = None;
            }
            Err(OpenError::WrongPassword) => {
                self.needs_password = true;
                self.password_error = Some("Incorrect password. Please try again.".to_string());
                self.error = None;
            }
            Err(err) => {
                self.needs_password = false;
                self.error = Some(format!("Unable to open PDF: {err}"));
            }
        }
    }

    fn rebuild_renderer(&mut self) {
        let Some(bytes) = self.bytes.clone() else {
            return;
        };
        let generation = if let Ok(mut guard) = self.shared.lock() {
            guard.generation = guard.generation.wrapping_add(1).max(1);
            guard.mode = self.reading_mode;
            guard.pages.clear();
            guard.total_page_bytes = 0;
            guard.fallback_pages.clear();
            guard.thumbs.clear();
            guard.total_thumb_bytes = 0;
            guard.last_queue.clear();
            guard.has_work.store(true, Ordering::Release);
            guard.generation
        } else {
            return;
        };

        let cfg = RenderConfig {
            password: self.password.clone(),
            reading_colors: self.reading_mode.to_reading_colors(),
            ..Default::default()
        }
        .on_screen();

        let new_pool = RenderPool::new(bytes, pool_thread_count(), cfg);

        // Immediately pre-warm initial visible pages before GPUI even paints frame 1.
        let sf = f32::from_bits(self.last_scale_bits.load(Ordering::Relaxed)).max(1.0);
        let anchor = self.active_page();
        let page_count = self.page_count();
        let mut initial_reqs = Vec::new();
        for offset in 0..3usize {
            let p = anchor + offset;
            if p >= page_count {
                break;
            }
            let full_scale = self.page_render_scale(p, sf);
            if offset == 0 {
                let preview_scale = (full_scale * 0.35).clamp(0.35, 0.70);
                initial_reqs.push(RenderRequest {
                    page: p,
                    kind: RequestKind::Pixels,
                    tile: None,
                    scale: preview_scale,
                    tag: encode_tag(generation, self.rotation_deg, TAG_KIND_PREVIEW),
                    preview: true,
                });
            }
            initial_reqs.push(RenderRequest {
                page: p,
                kind: RequestKind::Pixels,
                tile: None,
                scale: full_scale,
                tag: encode_tag(generation, self.rotation_deg, TAG_KIND_FULL),
                preview: false,
            });
        }
        if !initial_reqs.is_empty() {
            new_pool.set_queue(initial_reqs.clone());
            if let Ok(mut g) = self.shared.lock() {
                g.last_queue = initial_reqs;
                g.has_work.store(true, Ordering::Release);
            }
        }

        if let Ok(mut slot) = self.pool.lock() {
            *slot = Some(new_pool);
        }
    }

    fn ensure_notifier(&self, cx: &mut Context<TeldriveApp>) {
        let (dirty, has_work) = {
            let Ok(mut g) = self.shared.lock() else {
                return;
            };
            if g.notifier_started {
                return;
            }
            g.notifier_started = true;
            (g.dirty.clone(), g.has_work.clone())
        };
        let weak_shared = Arc::downgrade(&self.shared);
        let weak_pool = Arc::downgrade(&self.pool);
        let visible_page = self.visible_page.clone();

        cx.spawn(async move |this, cx| {
            let mut idle_ticks: u32 = 0;
            loop {
                let delay = if has_work.load(Ordering::Acquire) {
                    Duration::from_millis(8)
                } else {
                    Duration::from_millis(80)
                };
                cx.background_executor().timer(delay).await;

                let (Some(shared), Some(pool_slot)) = (weak_shared.upgrade(), weak_pool.upgrade())
                else {
                    break;
                };

                let anchor = visible_page.load(Ordering::Relaxed);
                let got_results = cx
                    .background_executor()
                    .spawn(async move { drain_pool_results(&pool_slot, &shared, anchor) })
                    .await;

                if got_results {
                    idle_ticks = 0;
                } else if has_work.load(Ordering::Acquire) {
                    idle_ticks += 1;
                    // After ~1.5s of no new completions, back off to idle polling.
                    if idle_ticks > 180 {
                        has_work.store(false, Ordering::Release);
                        idle_ticks = 0;
                    }
                }

                if (got_results || dirty.swap(false, Ordering::AcqRel))
                    && this.update(cx, |_, cx| cx.notify()).is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn page_count(&self) -> usize {
        self.doc_info.as_ref().map(|d| d.pages.len()).unwrap_or(0)
    }

    pub fn active_page(&self) -> usize {
        let count = self.page_count();
        if count == 0 {
            return 0;
        }
        self.visible_page.load(Ordering::Relaxed).min(count - 1)
    }

    pub fn reset_canvas_scroll(&self) {
        self.canvas_scroll.set_offset(point(px(0.0), px(0.0)));
    }

    fn page_render_scale(&self, page: usize, scale_factor: f32) -> f32 {
        let (pw, ph) = self
            .doc_info
            .as_ref()
            .and_then(|d| d.pages.get(page))
            .map(|p| (p.width, p.height))
            .unwrap_or((612.0, 792.0));
        let desired_scale = self.zoom * PDF_PT_TO_CSS_PX * scale_factor.max(0.5);
        effective_scale(pw, ph, desired_scale).max(0.5)
    }

    fn page_css_size(&self, page: usize, scale_factor: f32) -> (f32, f32) {
        let sf = scale_factor.max(0.5);
        self.doc_info
            .as_ref()
            .and_then(|d| d.pages.get(page))
            .map(|p| {
                let rscale = self.page_render_scale(page, sf);
                let phys_w = device_pixels(p.width, rscale);
                let phys_h = device_pixels(p.height, rscale);
                let (w_dp, h_dp) = if self.rotation_deg % 180 == 90 {
                    (phys_h, phys_w)
                } else {
                    (phys_w, phys_h)
                };
                ((w_dp as f32 / sf).max(120.0), (h_dp as f32 / sf).max(120.0))
            })
            .unwrap_or((680.0, 880.0))
    }

    fn page_top_y(&self, page: usize) -> f32 {
        let sf = f32::from_bits(self.last_scale_bits.load(Ordering::Relaxed)).max(0.5);
        let pad_y = snap_to_device_px(CANVAS_PAD_Y, sf);
        let gap_y = snap_to_device_px(PAGE_GAP_PX, sf);
        let mut y = pad_y;
        for idx in 0..page.min(self.page_count()) {
            let (_, h) = self.page_css_size(idx, sf);
            y += h + gap_y;
        }
        (y - pad_y).max(0.0)
    }

    fn scroll_to_page(&self, page: usize) {
        let cur = self.canvas_scroll.offset();
        let target_y = self.page_top_y(page);
        self.canvas_scroll.set_offset(point(cur.x, px(-target_y)));
    }

    /// Scroll the PDF page canvas vertically by `dy_px` (> 0 scrolls down, < 0 scrolls up).
    pub fn scroll_canvas_by(&self, dy_px: f32) {
        let cur = self.canvas_scroll.offset();
        let max = self.canvas_scroll.max_offset();
        let min_y: f32 = (-max.y).into();
        let cur_y: f32 = cur.y.into();
        let next_y = (cur_y - dy_px).clamp(min_y.min(0.0), 0.0);
        self.canvas_scroll.set_offset(point(cur.x, px(next_y)));
    }

    pub fn go_to_page(&mut self, page: usize) {
        let count = self.page_count();
        if count == 0 {
            return;
        }
        let target = page.min(count - 1);
        self.current_page = target;
        self.visible_page.store(target, Ordering::Relaxed);
        self.scroll_to_page(target);
    }

    pub fn prev_page(&mut self) {
        let cur = self.active_page();
        if cur > 0 {
            self.go_to_page(cur - 1);
        }
    }

    pub fn next_page(&mut self) {
        let cur = self.active_page();
        let count = self.page_count();
        if cur + 1 < count {
            self.go_to_page(cur + 1);
        }
    }

    pub fn zoom_in(&mut self) {
        let anchor = self.active_page();
        self.zoom = (self.zoom + 0.15).min(3.0);
        self.scroll_to_page(anchor);
    }

    pub fn zoom_out(&mut self) {
        let anchor = self.active_page();
        self.zoom = (self.zoom - 0.15).max(0.45);
        self.scroll_to_page(anchor);
    }

    pub fn reset_zoom(&mut self) {
        let anchor = self.active_page();
        self.zoom = 1.0;
        self.scroll_to_page(anchor);
    }

    pub fn fit_width(&mut self) {
        let anchor = self.active_page();
        if let Some(page) = self
            .doc_info
            .as_ref()
            .and_then(|d| d.pages.get(anchor))
        {
            let base_w = if self.rotation_deg % 180 == 90 {
                page.height
            } else {
                page.width
            };
            let css_w = (base_w * PDF_PT_TO_CSS_PX).max(100.0);
            let viewport_w: f32 = self.canvas_scroll.bounds().size.width.into();
            let target_w = if viewport_w > 200.0 {
                (viewport_w - 72.0).max(320.0)
            } else {
                820.0
            };
            self.zoom = (target_w / css_w).clamp(0.45, 3.0);
        } else {
            self.zoom = 1.0;
        }
        self.scroll_to_page(anchor);
    }

    pub fn rotate_cw(&mut self) {
        let anchor = self.active_page();
        self.rotation_deg = (self.rotation_deg + 90) % 360;
        self.scroll_to_page(anchor);
    }

    pub fn rotate_ccw(&mut self) {
        let anchor = self.active_page();
        self.rotation_deg = (self.rotation_deg + 270) % 360;
        self.scroll_to_page(anchor);
    }

    pub fn set_reading_mode(&mut self, mode: PdfReadingMode) {
        if self.reading_mode == mode {
            return;
        }
        self.reading_mode = mode;
        self.rebuild_renderer();
    }

    pub fn toggle_sidebar(&mut self, tab: PdfSidebarTab) {
        if self.sidebar_tab == Some(tab) {
            self.sidebar_tab = None;
        } else {
            self.sidebar_tab = Some(tab);
        }
    }

    pub fn toggle_default_sidebar(&mut self) {
        if self.sidebar_tab.is_some() {
            self.sidebar_tab = None;
        } else {
            let has_outline = self
                .doc_info
                .as_ref()
                .map(|d| !d.outline.is_empty())
                .unwrap_or(false);
            self.sidebar_tab = Some(if has_outline {
                PdfSidebarTab::Outline
            } else {
                PdfSidebarTab::Thumbnails
            });
        }
    }

    pub fn toggle_outline_node(&mut self, path: Vec<usize>) {
        if !self.expanded_outline.remove(&path) {
            self.expanded_outline.insert(path);
        }
    }

    pub fn expand_all_outline(&mut self) {
        let Some(ref info) = self.doc_info else {
            return;
        };
        self.expanded_outline.clear();
        collect_all_branch_paths(&info.outline, &mut Vec::new(), &mut self.expanded_outline);
    }

    pub fn collapse_all_outline(&mut self) {
        self.expanded_outline.clear();
    }

    pub fn toggle_find(&mut self) {
        self.find_open = !self.find_open;
    }

    pub fn set_find_query(&mut self, query: String) {
        self.find_query = query;
        self.find_matches.clear();
        self.find_cursor = 0;

        let needle = self.find_query.trim().to_string();
        if needle.is_empty() {
            return;
        }
        let total_pages = self.page_count().min(MAX_SEARCH_PAGES);
        let Some(bytes) = self.bytes.clone() else {
            return;
        };

        let mut text_renderer: Option<PageRenderer> = None;

        for page_idx in 0..total_pages {
            let cached = self
                .shared
                .lock()
                .ok()
                .and_then(|g| g.text.get(&page_idx).cloned());

            let page_text = if let Some(t) = cached {
                Some(t)
            } else {
                let r = text_renderer.get_or_insert_with(|| {
                    let cfg = RenderConfig {
                        password: self.password.clone(),
                        ..Default::default()
                    };
                    PageRenderer::new(bytes.clone(), cfg)
                });
                let rendered = r.render(RenderRequest {
                    page: page_idx,
                    kind: RequestKind::Text,
                    tile: None,
                    scale: 1.0,
                    tag: 0,
                    preview: false,
                });
                if let Some(t) = rendered.text {
                    if let Ok(mut g) = self.shared.lock() {
                        g.text.insert(page_idx, t.clone());
                    }
                    Some(t)
                } else {
                    None
                }
            };

            if let Some(t) = page_text {
                let hits = t.find(&needle).len();
                if hits > 0 {
                    self.find_matches.push((page_idx, hits));
                }
            }
        }

        if let Some(&(first_page, _)) = self.find_matches.first() {
            self.go_to_page(first_page);
        }
    }

    pub fn step_find(&mut self, delta: isize) {
        if self.find_matches.is_empty() {
            return;
        }
        let len = self.find_matches.len() as isize;
        let next = (self.find_cursor as isize + delta).rem_euclid(len) as usize;
        self.find_cursor = next;
        if let Some(&(page_idx, _)) = self.find_matches.get(next) {
            self.go_to_page(page_idx);
        }
    }

    pub fn total_find_hits(&self) -> usize {
        self.find_matches.iter().map(|(_, hits)| *hits).sum()
    }

    pub fn current_page_hits(&self) -> usize {
        let cur = self.active_page();
        self.find_matches
            .iter()
            .find(|(p, _)| *p == cur)
            .map(|(_, hits)| *hits)
            .unwrap_or(0)
    }

    /// Synchronize `RenderPool`'s strict priority queue with the currently visible
    /// pages, predictive adjacent prefetch pages, and (if open) visible thumbnails.
    /// Obsolete in-flight renders are automatically cancelled by `RenderPool::set_queue`.
    fn sync_render_queue(
        &self,
        visible_pages: &[usize],
        anchor_page: usize,
        thumb_pages: &[usize],
        scale_factor: f32,
    ) {
        self.last_scale_bits
            .store(scale_factor.to_bits(), Ordering::Relaxed);
        let page_count = self.page_count();
        if page_count == 0 {
            return;
        }

        let Ok(mut g) = self.shared.lock() else {
            return;
        };
        let generation = g.generation;
        let mode = self.reading_mode;
        let rot = self.rotation_deg;
        let mut desired: Vec<RenderRequest> = Vec::with_capacity(visible_pages.len() * 2 + 12);

        // Order visible pages closest to the active page first.
        let mut ordered_visible: Vec<usize> = visible_pages.to_vec();
        ordered_visible.sort_by_key(|p| p.abs_diff(anchor_page));

        // 1. Instant fast-preview pass for any visible page with no cached image at all,
        //    paired with its full-res request right behind it so multi-threaded workers
        //    paint the preview in ~15ms while full-res finishes right behind it.
        for &p in &ordered_visible {
            let full_scale = self.page_render_scale(p, scale_factor);
            let key = PageCacheKey {
                page: p,
                scale_q100: (full_scale * 100.0).round() as u32,
                rotation_deg: rot,
                mode,
            };
            if g.pages.contains_key(&key) {
                continue;
            }
            let has_fallback = g.fallback_pages.contains_key(&(p, rot, mode));
            if !has_fallback {
                let preview_scale = (full_scale * 0.35).clamp(0.35, 0.70);
                desired.push(RenderRequest {
                    page: p,
                    kind: RequestKind::Pixels,
                    tile: None,
                    scale: preview_scale,
                    tag: encode_tag(generation, rot, TAG_KIND_PREVIEW),
                    preview: true,
                });
            }
            desired.push(RenderRequest {
                page: p,
                kind: RequestKind::Pixels,
                tile: None,
                scale: full_scale,
                tag: encode_tag(generation, rot, TAG_KIND_FULL),
                preview: false,
            });
        }

        // 2. Predictive full-res prefetch around active page (forward-biased: +1, -1, +2, +3, -2, +4).
        let prefetch_offsets: [isize; 6] = [1, -1, 2, 3, -2, 4];
        for delta in prefetch_offsets {
            let target = anchor_page as isize + delta;
            if target < 0 || target as usize >= page_count {
                continue;
            }
            let p = target as usize;
            if ordered_visible.contains(&p) {
                continue;
            }
            let full_scale = self.page_render_scale(p, scale_factor);
            let key = PageCacheKey {
                page: p,
                scale_q100: (full_scale * 100.0).round() as u32,
                rotation_deg: rot,
                mode,
            };
            if g.pages.contains_key(&key) {
                continue;
            }
            desired.push(RenderRequest {
                page: p,
                kind: RequestKind::Pixels,
                tile: None,
                scale: full_scale,
                tag: encode_tag(generation, rot, TAG_KIND_FULL),
                preview: false,
            });
        }

        // 3. Lowest priority: visible sidebar thumbnails (only when Thumbnails tab is open).
        if !thumb_pages.is_empty() {
            let thumb_scale = (0.28 * scale_factor).clamp(0.28, 0.72);
            let t_scale_q100 = (thumb_scale * 100.0).round() as u32;
            for &p in thumb_pages {
                if g.thumbs.contains_key(&(p, mode, t_scale_q100)) {
                    continue;
                }
                desired.push(RenderRequest {
                    page: p,
                    kind: RequestKind::Pixels,
                    tile: None,
                    scale: thumb_scale,
                    tag: encode_tag(generation, 0, TAG_KIND_THUMB),
                    preview: true,
                });
            }
        }

        if desired != g.last_queue {
            let has_items = !desired.is_empty();
            g.last_queue = desired.clone();
            g.has_work.store(has_items, Ordering::Release);
            drop(g);
            if let Ok(pool_guard) = self.pool.lock()
                && let Some(ref pool) = *pool_guard
            {
                pool.set_queue(desired);
            }
        }
    }

    /// Non-blocking cache lookup for a full page.
    fn get_page_slot(&self, page: usize, scale_factor: f32) -> PageRenderSlot {
        let render_scale = self.page_render_scale(page, scale_factor);
        let key = PageCacheKey {
            page,
            scale_q100: (render_scale * 100.0).round() as u32,
            rotation_deg: self.rotation_deg,
            mode: self.reading_mode,
        };

        let Ok(mut guard) = self.shared.lock() else {
            return PageRenderSlot::Loading;
        };

        if guard.pages.contains_key(&key) {
            guard.seq += 1;
            let seq = guard.seq;
            if let Some(entry) = guard.pages.get_mut(&key) {
                entry.seq = seq;
                return PageRenderSlot::Exact {
                    width: entry.width,
                    height: entry.height,
                    image: entry.image.clone(),
                };
            }
        }

        if let Some((_, fallback)) = guard
            .fallback_pages
            .get(&(page, self.rotation_deg, self.reading_mode))
        {
            return PageRenderSlot::Fallback(fallback.clone());
        }

        PageRenderSlot::Loading
    }

    /// Non-blocking cache lookup for a sidebar thumbnail.
    fn get_thumb(&self, page: usize, scale_factor: f32) -> Option<Arc<RenderImage>> {
        let thumb_scale = (0.28 * scale_factor).clamp(0.28, 0.72);
        let scale_q100 = (thumb_scale * 100.0).round() as u32;
        let key = (page, self.reading_mode, scale_q100);

        let Ok(mut guard) = self.shared.lock() else {
            return None;
        };
        if guard.thumbs.contains_key(&key) {
            guard.seq += 1;
            let seq = guard.seq;
            if let Some(entry) = guard.thumbs.get_mut(&key) {
                entry.seq = seq;
                return Some(entry.image.clone());
            }
        }
        None
    }
}

/// Fast RGBA->BGRA conversion taking ownership of `pdfcraft_render::Pixels`
/// (in-place word swizzle on 0° rotation, zero redundant copy).
fn pixels_to_render_image(
    width: u32,
    height: u32,
    pixels: Pixels,
    rotation_deg: u16,
) -> Option<(u32, u32, Arc<RenderImage>)> {
    let mut words = pixels.into_words();
    // Little-endian RGBA word [R, G, B, A] = 0xAA_BB_GG_RR -> BGRA [B, G, R, A] = 0xAA_RR_GG_BB.
    for w in &mut words {
        let v = *w;
        *w = (v & 0xFF00_FF00) | ((v & 0x00FF_0000) >> 16) | ((v & 0x0000_00FF) << 16);
    }
    let mut bytes = Vec::with_capacity(words.len() * 4);
    for w in words {
        bytes.extend_from_slice(&w.to_ne_bytes());
    }
    let mut img_buf = image::RgbaImage::from_raw(width, height, bytes)?;
    img_buf = match rotation_deg % 360 {
        90 => image::imageops::rotate90(&img_buf),
        180 => image::imageops::rotate180(&img_buf),
        270 => image::imageops::rotate270(&img_buf),
        _ => img_buf,
    };
    let final_w = img_buf.width();
    let final_h = img_buf.height();
    Some((
        final_w,
        final_h,
        Arc::new(RenderImage::new(smallvec![image::Frame::new(img_buf)])),
    ))
}

fn dark_scrollbar_styles(s: ScrollbarStyles) -> ScrollbarStyles {
    s.track(|t| {
        t.bg(gpui::hsla(0.0, 0.0, 1.0, 0.07))
            .border_color(gpui::hsla(0.0, 0.0, 1.0, 0.12))
            .width(px(12.0))
    })
    .thumb(|t| {
        t.bg(gpui::hsla(0.0, 0.0, 1.0, 0.44))
            .width(px(8.0))
            .inset(px(2.0))
            .radius(px(4.0))
            .min_length(px(36.0))
    })
    .thumb_hover(|t| t.bg(gpui::hsla(0.0, 0.0, 1.0, 0.64)))
    .thumb_active(|t| t.bg(gpui::hsla(0.0, 0.0, 1.0, 0.82)))
}

struct OutlineRow {
    path: Vec<usize>,
    depth: usize,
    title: String,
    page: Option<usize>,
    has_children: bool,
    is_expanded: bool,
    bold: bool,
    italic: bool,
}

fn seed_expanded_outline(
    items: &[OutlineItem],
    prefix: &mut Vec<usize>,
    expanded: &mut HashSet<Vec<usize>>,
) {
    for (idx, item) in items.iter().enumerate() {
        if !item.children.is_empty() {
            prefix.push(idx);
            if item.open {
                expanded.insert(prefix.clone());
            }
            seed_expanded_outline(&item.children, prefix, expanded);
            prefix.pop();
        }
    }
}

fn collect_all_branch_paths(
    items: &[OutlineItem],
    prefix: &mut Vec<usize>,
    expanded: &mut HashSet<Vec<usize>>,
) {
    for (idx, item) in items.iter().enumerate() {
        if !item.children.is_empty() {
            prefix.push(idx);
            expanded.insert(prefix.clone());
            collect_all_branch_paths(&item.children, prefix, expanded);
            prefix.pop();
        }
    }
}

fn flatten_visible_outline(
    items: &[OutlineItem],
    depth: usize,
    prefix: &mut Vec<usize>,
    expanded: &HashSet<Vec<usize>>,
    out: &mut Vec<OutlineRow>,
) {
    for (idx, item) in items.iter().enumerate() {
        prefix.push(idx);
        let has_children = !item.children.is_empty();
        let is_expanded = has_children && expanded.contains(prefix.as_slice());
        out.push(OutlineRow {
            path: prefix.clone(),
            depth,
            title: item.title.clone(),
            page: item.page,
            has_children,
            is_expanded,
            bold: item.bold,
            italic: item.italic,
        });
        if is_expanded && depth < 8 {
            flatten_visible_outline(&item.children, depth + 1, prefix, expanded, out);
        }
        prefix.pop();
    }
}

pub fn render_pdf_viewer(
    app: &TeldriveApp,
    find_input: &Entity<InputState>,
    password_input: &Entity<InputState>,
    window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let c = cx.hero_theme().colors;
    let entity = cx.entity().clone();
    let preview_focus = app.preview_focus_handle.clone();
    let scale_factor = window.scale_factor().max(1.0);
    let Some(ref preview) = app.preview else {
        return div().into_any_element();
    };
    let pdf = &preview.pdf;
    pdf.ensure_notifier(cx);

    // 1. Password-protected PDF unlock card
    if pdf.needs_password {
        let pass_err = pdf.password_error.clone();
        let pass_input_for_btn = password_input.clone();
        return div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .bg(pdf.reading_mode.canvas_backdrop())
            .child(
                div()
                    .w(px(380.0))
                    .p(px(24.0))
                    .rounded(px(18.0))
                    .bg(c.surface)
                    .border_1()
                    .border_color(c.border)
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .size(px(38.0))
                                    .rounded(px(10.0))
                                    .bg(gpui::hsla(c.accent.h, c.accent.s, c.accent.l, 0.16))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(icon_svg(icons::LOCK, 18.0, c.accent)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(15.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c.foreground)
                                            .child("Password-protected PDF"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(c.muted)
                                            .child("Enter the document password to unlock."),
                                    ),
                            ),
                    )
                    .child(Input::new(password_input))
                    .when_some(pass_err, |d, err| {
                        d.child(
                            div()
                                .text_size(px(12.0))
                                .text_color(c.danger)
                                .child(err),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .child(
                                Button::new("pdf-unlock-btn")
                                    .label("Unlock PDF")
                                    .primary()
                                    .with_size(HeroSize::Sm)
                                    .on_click({
                                        let entity = entity.clone();
                                        let preview_focus = preview_focus.clone();
                                        move |_, window, cx| {
                                            let pwd =
                                                pass_input_for_btn.read(cx).value().to_string();
                                            entity.update(cx, |this, cx| {
                                                if let Some(ref mut p) = this.preview {
                                                    p.pdf.unlock_with_password(pwd);
                                                    if !p.pdf.needs_password {
                                                        window.focus(&preview_focus, cx);
                                                    }
                                                    cx.notify();
                                                }
                                            });
                                        }
                                    }),
                            ),
                    ),
            )
            .into_any_element();
    }

    // 2. Parse / open error state
    if let Some(ref err) = pdf.error {
        return div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .bg(pdf.reading_mode.canvas_backdrop())
            .child(
                div()
                    .max_w(px(440.0))
                    .p(px(24.0))
                    .rounded(px(16.0))
                    .bg(c.surface)
                    .border_1()
                    .border_color(c.border)
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
                    .child(icon_svg(icons::FILE_PDF, 34.0, c.danger))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c.foreground)
                            .child("Could not render PDF"),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(c.muted)
                            .child(err.clone()),
                    ),
            )
            .into_any_element();
    }

    let Some(ref info) = pdf.doc_info else {
        return div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(pdf.reading_mode.canvas_backdrop())
            .child(
                div()
                    .text_size(px(13.5))
                    .text_color(c.muted)
                    .child("Opening PDF document…"),
            )
            .into_any_element();
    };

    let page_count = info.pages.len();

    // Compute continuous vertical layout for all pages and derive live active page from scroll.
    let pad_y = snap_to_device_px(CANVAS_PAD_Y, scale_factor);
    let gap_y = snap_to_device_px(PAGE_GAP_PX, scale_factor);
    let mut page_layouts: Vec<(f32, f32, f32)> = Vec::with_capacity(page_count);
    let mut cursor_y = pad_y;
    for idx in 0..page_count {
        let (css_w, css_h) = pdf.page_css_size(idx, scale_factor);
        page_layouts.push((cursor_y, css_w, css_h));
        cursor_y += css_h + gap_y;
    }

    let offset_y: f32 = pdf.canvas_scroll.offset().y.into();
    let scroll_top = (-offset_y).max(0.0);
    let bounds_h: f32 = pdf.canvas_scroll.bounds().size.height.into();
    let viewport_h = if bounds_h > 100.0 { bounds_h } else { 900.0 };
    let probe_y = scroll_top + viewport_h * 0.30;

    let current_page = if page_count == 0 {
        0
    } else {
        let detected = page_layouts
            .iter()
            .enumerate()
            .find(|(_, (y, _, h))| probe_y <= y + h + PAGE_GAP_PX * 0.5)
            .map(|(i, _)| i)
            .unwrap_or(page_count - 1);
        pdf.visible_page.store(detected, Ordering::Relaxed);
        detected
    };

    let zoom_pct = (pdf.zoom * 100.0).round() as u32;
    let sidebar_tab = pdf.sidebar_tab;
    let reading_mode = pdf.reading_mode;
    let find_open = pdf.find_open;
    let find_hits = pdf.total_find_hits();
    let find_pages = pdf.find_matches.len();
    let find_cursor = pdf.find_cursor;
    let current_page_hits = pdf.current_page_hits();

    let bar_bg = gpui::hsla(0.0, 0.0, 0.09, 0.96);
    let bar_border = gpui::hsla(0.0, 0.0, 1.0, 0.10);
    let fg = gpui::hsla(0.0, 0.0, 0.95, 1.0);
    let muted = gpui::hsla(0.0, 0.0, 0.65, 1.0);
    let hover_bg = gpui::hsla(0.0, 0.0, 1.0, 0.10);
    let active_bg = gpui::hsla(c.accent.h, c.accent.s, c.accent.l, 0.22);

    // 3. Top PDF Reader Toolbar
    let toolbar = div()
        .min_h(px(46.0))
        .px(px(14.0))
        .py(px(6.0))
        .bg(bar_bg)
        .border_b_1()
        .border_color(bar_border)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .flex_wrap()
        // Left: Sidebar toggles + Page navigation
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(pdf_tool_btn(
                    "pdf-tab-outline",
                    icons::LIST_UL,
                    sidebar_tab == Some(PdfSidebarTab::Outline),
                    c.accent,
                    fg,
                    hover_bg,
                    active_bg,
                    {
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    p.pdf.toggle_sidebar(PdfSidebarTab::Outline);
                                    cx.notify();
                                }
                            });
                        }
                    },
                ))
                .child(pdf_tool_btn(
                    "pdf-tab-thumbs",
                    icons::LAYOUT_CELLS,
                    sidebar_tab == Some(PdfSidebarTab::Thumbnails),
                    c.accent,
                    fg,
                    hover_bg,
                    active_bg,
                    {
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    p.pdf.toggle_sidebar(PdfSidebarTab::Thumbnails);
                                    cx.notify();
                                }
                            });
                        }
                    },
                ))
                .child(div().w(px(1.0)).h(px(18.0)).mx(px(4.0)).bg(bar_border))
                .child(pdf_tool_btn(
                    "pdf-prev-page",
                    icons::CHEVRON_LEFT,
                    false,
                    c.accent,
                    if current_page > 0 { fg } else { muted },
                    hover_bg,
                    active_bg,
                    {
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    p.pdf.prev_page();
                                    cx.notify();
                                }
                            });
                        }
                    },
                ))
                .child(
                    div()
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(8.0))
                        .bg(gpui::hsla(0.0, 0.0, 1.0, 0.06))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(fg)
                        .child(format!("{} / {}", current_page + 1, page_count.max(1))),
                )
                .child(pdf_tool_btn(
                    "pdf-next-page",
                    icons::CHEVRON_RIGHT,
                    false,
                    c.accent,
                    if current_page + 1 < page_count {
                        fg
                    } else {
                        muted
                    },
                    hover_bg,
                    active_bg,
                    {
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    p.pdf.next_page();
                                    cx.notify();
                                }
                            });
                        }
                    },
                )),
        )
        // Center: Zoom + Fit + Rotate
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(pdf_tool_btn(
                    "pdf-zoom-out",
                    icons::MAGNIFIER_MINUS,
                    false,
                    c.accent,
                    fg,
                    hover_bg,
                    active_bg,
                    {
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    p.pdf.zoom_out();
                                    cx.notify();
                                }
                            });
                        }
                    },
                ))
                .child(
                    div()
                        .id("pdf-zoom-reset")
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(8.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(fg)
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    if let Some(ref mut p) = this.preview {
                                        p.pdf.reset_zoom();
                                        cx.notify();
                                    }
                                });
                            }
                        })
                        .child(format!("{zoom_pct}%")),
                )
                .child(pdf_tool_btn(
                    "pdf-zoom-in",
                    icons::MAGNIFIER_PLUS,
                    false,
                    c.accent,
                    fg,
                    hover_bg,
                    active_bg,
                    {
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    p.pdf.zoom_in();
                                    cx.notify();
                                }
                            });
                        }
                    },
                ))
                .child(
                    div()
                        .id("pdf-fit-width")
                        .px(px(9.0))
                        .py(px(4.0))
                        .rounded(px(8.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .text_size(px(12.0))
                        .text_color(fg)
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    if let Some(ref mut p) = this.preview {
                                        p.pdf.fit_width();
                                        cx.notify();
                                    }
                                });
                            }
                        })
                        .child("Fit"),
                )
                .child(div().w(px(1.0)).h(px(18.0)).mx(px(4.0)).bg(bar_border))
                .child(pdf_tool_btn(
                    "pdf-rotate-cw",
                    icons::ARROW_ROTATE_RIGHT,
                    false,
                    c.accent,
                    fg,
                    hover_bg,
                    active_bg,
                    {
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    p.pdf.rotate_cw();
                                    cx.notify();
                                }
                            });
                        }
                    },
                )),
        )
        // Right: Built-in pdfcraft-render color modes + Find toggle
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(3.0))
                .children(PdfReadingMode::ALL.into_iter().map(|mode| {
                    let active = reading_mode == mode;
                    let entity = entity.clone();
                    div()
                        .id(("pdf-mode", mode as usize))
                        .px(px(7.0))
                        .py(px(4.0))
                        .rounded(px(7.0))
                        .cursor_pointer()
                        .bg(if active {
                            active_bg
                        } else {
                            gpui::hsla(0.0, 0.0, 0.0, 0.0)
                        })
                        .hover(move |s| s.bg(if active { active_bg } else { hover_bg }))
                        .text_size(px(11.5))
                        .font_weight(if active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if active { c.accent } else { muted })
                        .on_click(move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    p.pdf.set_reading_mode(mode);
                                    cx.notify();
                                }
                            });
                        })
                        .child(mode.label())
                }))
                .child(div().w(px(1.0)).h(px(18.0)).mx(px(4.0)).bg(bar_border))
                .child(pdf_tool_btn(
                    "pdf-find-toggle",
                    icons::MAGNIFIER,
                    find_open,
                    c.accent,
                    fg,
                    hover_bg,
                    active_bg,
                    {
                        let entity = entity.clone();
                        let find_input = find_input.clone();
                        move |_, window, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    p.pdf.toggle_find();
                                    if p.pdf.find_open {
                                        let fh = find_input.read(cx).focus_handle(cx);
                                        window.focus(&fh, cx);
                                    } else {
                                        window.focus(&this.preview_focus_handle, cx);
                                    }
                                    cx.notify();
                                }
                            });
                        }
                    },
                )),
        );

    // 4. Optional Find Bar
    let find_bar = find_open.then(|| {
        let status_text = if pdf.find_query.trim().is_empty() {
            "Type to search PDF text".to_string()
        } else if find_hits == 0 {
            "No matches".to_string()
        } else {
            format!(
                "Page {}/{} ({} hits{})",
                find_cursor + 1,
                find_pages,
                find_hits,
                if current_page_hits > 0 {
                    format!(", {current_page_hits} on page")
                } else {
                    String::new()
                }
            )
        };

        div()
            .px(px(14.0))
            .py(px(6.0))
            .bg(gpui::hsla(0.0, 0.0, 0.07, 0.96))
            .border_b_1()
            .border_color(bar_border)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(div().w(px(260.0)).child(Input::new(find_input)))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(if find_hits > 0 { fg } else { muted })
                    .child(status_text),
            )
            .child(pdf_tool_btn(
                "pdf-find-prev",
                icons::CHEVRON_UP,
                false,
                c.accent,
                fg,
                hover_bg,
                active_bg,
                {
                    let entity = entity.clone();
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            if let Some(ref mut p) = this.preview {
                                p.pdf.step_find(-1);
                                cx.notify();
                            }
                        });
                    }
                },
            ))
            .child(pdf_tool_btn(
                "pdf-find-next",
                icons::CHEVRON_DOWN,
                false,
                c.accent,
                fg,
                hover_bg,
                active_bg,
                {
                    let entity = entity.clone();
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            if let Some(ref mut p) = this.preview {
                                p.pdf.step_find(1);
                                cx.notify();
                            }
                        });
                    }
                },
            ))
    });

    // 5. Optional Left Sidebar (Collapsible Outline or Async Thumbnails) with Visible Scrollbar
    let sidebar = sidebar_tab.map(|tab| {
        let mut list = div()
            .id("pdf-sidebar-scroll")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&pdf.sidebar_scroll)
            .p(px(10.0))
            .pr(px(16.0))
            .flex()
            .flex_col()
            .gap(px(3.0));

        let header_el = match tab {
            PdfSidebarTab::Outline => {
                let has_nested = info.outline.iter().any(|i| !i.children.is_empty());
                if info.outline.is_empty() {
                    list = list.child(
                        div()
                            .p(px(14.0))
                            .text_size(px(12.5))
                            .text_color(muted)
                            .child("No table of contents in this PDF."),
                    );
                } else {
                    let mut rows = Vec::new();
                    flatten_visible_outline(
                        &info.outline,
                        0,
                        &mut Vec::new(),
                        &pdf.expanded_outline,
                        &mut rows,
                    );
                    for (idx, row) in rows.into_iter().enumerate() {
                        let is_active = row.page == Some(current_page);
                        let target_page = row.page;
                        let path_for_toggle = row.path.clone();
                        let path_for_row = row.path;
                        let has_children = row.has_children;
                        let is_expanded = row.is_expanded;
                        let entity_row = entity.clone();
                        let entity_chevron = entity.clone();
                        let focus_row = preview_focus.clone();

                        list = list.child(
                            div()
                                .id(("pdf-outline-item", idx))
                                .pl(px(6.0 + (row.depth.min(6) as f32) * 14.0))
                                .pr(px(8.0))
                                .py(px(5.0))
                                .rounded(px(7.0))
                                .cursor_pointer()
                                .bg(if is_active {
                                    active_bg
                                } else {
                                    gpui::hsla(0.0, 0.0, 0.0, 0.0)
                                })
                                .hover(move |s| {
                                    s.bg(if is_active { active_bg } else { hover_bg })
                                })
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .on_click(move |_, window, cx| {
                                    entity_row.update(cx, |this, cx| {
                                        if let Some(ref mut p) = this.preview {
                                            if let Some(p_idx) = target_page {
                                                p.pdf.go_to_page(p_idx);
                                            } else if has_children {
                                                p.pdf.toggle_outline_node(path_for_row.clone());
                                            }
                                            window.focus(&focus_row, cx);
                                            cx.notify();
                                        }
                                    });
                                })
                                .child(if has_children {
                                    div()
                                        .id(("pdf-outline-toggle", idx))
                                        .size(px(20.0))
                                        .flex_shrink_0()
                                        .rounded(px(5.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .hover(move |s| s.bg(hover_bg))
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation();
                                        })
                                        .on_click(move |_, _, cx| {
                                            cx.stop_propagation();
                                            entity_chevron.update(cx, |this, cx| {
                                                if let Some(ref mut p) = this.preview {
                                                    p.pdf.toggle_outline_node(
                                                        path_for_toggle.clone(),
                                                    );
                                                    cx.notify();
                                                }
                                            });
                                        })
                                        .child(icon_svg(
                                            if is_expanded {
                                                icons::CHEVRON_DOWN
                                            } else {
                                                icons::CHEVRON_RIGHT
                                            },
                                            11.0,
                                            muted,
                                        ))
                                        .into_any_element()
                                } else {
                                    div().w(px(20.0)).h(px(20.0)).flex_shrink_0().into_any_element()
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(12.5))
                                        .font_weight(if row.bold || is_active {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .when(row.italic, |d| d.italic())
                                        .text_color(if is_active { c.accent } else { fg })
                                        .child(row.title),
                                )
                                .when_some(target_page, |d, p_idx| {
                                    d.child(
                                        div()
                                            .flex_shrink_0()
                                            .text_size(px(11.0))
                                            .text_color(muted)
                                            .child(format!("{}", p_idx + 1)),
                                    )
                                }),
                        );
                    }
                }

                div()
                    .px(px(12.0))
                    .py(px(8.0))
                    .border_b_1()
                    .border_color(bar_border)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(muted)
                            .child("Contents"),
                    )
                    .when(has_nested, |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .id("pdf-outline-expand-all")
                                        .px(px(6.0))
                                        .py(px(2.0))
                                        .rounded(px(5.0))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(hover_bg))
                                        .text_size(px(11.0))
                                        .text_color(muted)
                                        .on_click({
                                            let entity = entity.clone();
                                            move |_, _, cx| {
                                                entity.update(cx, |this, cx| {
                                                    if let Some(ref mut p) = this.preview {
                                                        p.pdf.expand_all_outline();
                                                        cx.notify();
                                                    }
                                                });
                                            }
                                        })
                                        .child("Expand"),
                                )
                                .child(
                                    div()
                                        .id("pdf-outline-collapse-all")
                                        .px(px(6.0))
                                        .py(px(2.0))
                                        .rounded(px(5.0))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(hover_bg))
                                        .text_size(px(11.0))
                                        .text_color(muted)
                                        .on_click({
                                            let entity = entity.clone();
                                            move |_, _, cx| {
                                                entity.update(cx, |this, cx| {
                                                    if let Some(ref mut p) = this.preview {
                                                        p.pdf.collapse_all_outline();
                                                        cx.notify();
                                                    }
                                                });
                                            }
                                        })
                                        .child("Collapse"),
                                ),
                        )
                    })
            }
            PdfSidebarTab::Thumbnails => {
                let window_start = current_page.saturating_sub(8);
                let window_end = (window_start + 24).min(page_count);
                for page_idx in window_start..window_end {
                    let is_active = page_idx == current_page;
                    let thumb = pdf.get_thumb(page_idx, scale_factor);
                    let label = info
                        .pages
                        .get(page_idx)
                        .map(|p| p.label.clone())
                        .unwrap_or_else(|| format!("{}", page_idx + 1));
                    let entity = entity.clone();
                    let focus_thumb = preview_focus.clone();

                    list = list.child(
                        div()
                            .id(("pdf-thumb", page_idx))
                            .p(px(8.0))
                            .rounded(px(10.0))
                            .cursor_pointer()
                            .border_1()
                            .border_color(if is_active { c.accent } else { bar_border })
                            .bg(if is_active {
                                active_bg
                            } else {
                                gpui::hsla(0.0, 0.0, 1.0, 0.03)
                            })
                            .hover(move |s| s.bg(if is_active { active_bg } else { hover_bg }))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(6.0))
                            .on_click(move |_, window, cx| {
                                entity.update(cx, |this, cx| {
                                    if let Some(ref mut p) = this.preview {
                                        p.pdf.go_to_page(page_idx);
                                        window.focus(&focus_thumb, cx);
                                        cx.notify();
                                    }
                                });
                            })
                            .child(match thumb {
                                Some(render_img) => img(render_img)
                                    .w(px(164.0))
                                    .h(px(210.0))
                                    .object_fit(gpui::ObjectFit::Contain)
                                    .rounded(px(4.0))
                                    .into_any_element(),
                                None => div()
                                    .w(px(164.0))
                                    .h(px(210.0))
                                    .rounded(px(4.0))
                                    .bg(gpui::hsla(0.0, 0.0, 1.0, 0.06))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(11.0))
                                    .text_color(muted)
                                    .child(format!("Page {}", page_idx + 1))
                                    .into_any_element(),
                            })
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_weight(if is_active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if is_active { c.accent } else { muted })
                                    .child(label),
                            ),
                    );
                }

                div()
                    .px(px(12.0))
                    .py(px(8.0))
                    .border_b_1()
                    .border_color(bar_border)
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(muted)
                    .child(format!("Pages ({page_count})"))
            }
        };

        div()
            .w(px(268.0))
            .h_full()
            .flex_shrink_0()
            .bg(gpui::hsla(0.0, 0.0, 0.07, 0.96))
            .border_r_1()
            .border_color(bar_border)
            .flex()
            .flex_col()
            .child(header_el)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(list)
                    .child(
                        Scrollbar::vertical(&pdf.sidebar_scroll)
                            .mode(ScrollbarMode::Always)
                            .styles(dark_scrollbar_styles),
                    ),
            )
    });

    // 6. Continuous Virtualized Multi-Page Viewport (Exact 1:1 Device-Pixel Snapped + High-Contrast Scrollbar)
    let vis_min = (scroll_top - viewport_h * 0.5).max(0.0);
    let vis_max = scroll_top + viewport_h * 1.5;

    let mut visible_pages: Vec<usize> = Vec::with_capacity(6);
    for (page_idx, &(y_top, _, css_h)) in page_layouts.iter().enumerate() {
        if (y_top + css_h) >= vis_min && y_top <= vis_max {
            visible_pages.push(page_idx);
        }
    }
    let thumb_pages: Vec<usize> = if sidebar_tab == Some(PdfSidebarTab::Thumbnails) {
        let window_start = current_page.saturating_sub(8);
        let window_end = (window_start + 24).min(page_count);
        (window_start..window_end).collect()
    } else {
        Vec::new()
    };
    pdf.sync_render_queue(&visible_pages, current_page, &thumb_pages, scale_factor);

    let bounds_w: f32 = pdf.canvas_scroll.bounds().size.width.into();
    let pad_x = snap_to_device_px(24.0, scale_factor);
    let pad_r = snap_to_device_px(32.0, scale_factor);
    let inner_viewport_w = if bounds_w > 120.0 {
        (bounds_w - pad_x - pad_r).max(0.0)
    } else {
        0.0
    };
    let paper_bg = reading_mode.paper_bg();

    let mut page_stack = div()
        .id("pdf-page-canvas")
        .size_full()
        .overflow_scroll()
        .track_scroll(&pdf.canvas_scroll)
        .py(px(pad_y))
        .pl(px(pad_x))
        .pr(px(pad_r))
        .flex()
        .flex_col()
        .items_start()
        .gap(px(gap_y))
        .on_mouse_down(MouseButton::Left, {
            let preview_focus = preview_focus.clone();
            move |_, window, cx| {
                window.focus(&preview_focus, cx);
            }
        })
        .on_scroll({
            let entity = entity.clone();
            move |event: &ScrollEvent, _, cx| {
                if event.modifiers.control || event.modifiers.platform {
                    let dy: f32 = match event.delta {
                        ScrollDelta::Lines(d) => d.y,
                        ScrollDelta::Pixels(d) => d.y.into(),
                    };
                    if dy != 0.0 {
                        entity.update(cx, |this, cx| {
                            if let Some(ref mut p) = this.preview {
                                if dy > 0.0 {
                                    p.pdf.zoom_in();
                                } else {
                                    p.pdf.zoom_out();
                                }
                                cx.notify();
                            }
                        });
                        cx.stop_propagation();
                    }
                } else {
                    // Refresh virtualization window and live page indicator on scroll.
                    entity.update(cx, |_, cx| cx.notify());
                }
            }
        });

    for (page_idx, &(y_top, css_w, css_h)) in page_layouts.iter().enumerate() {
        // Snap horizontal centering to an exact integer physical device pixel so
        // GPUI's `snap_bounds` never stretches a 1:1 raster by ±1px.
        let left_margin = if inner_viewport_w > css_w {
            let vp_dp = (inner_viewport_w * scale_factor).floor();
            let page_dp = (css_w * scale_factor).round();
            ((vp_dp - page_dp).max(0.0) * 0.5).floor() / scale_factor
        } else {
            0.0
        };

        let in_window = (y_top + css_h) >= vis_min && y_top <= vis_max;
        if !in_window {
            // Lightweight off-screen placeholder preserving exact document scroll height.
            page_stack = page_stack.child(
                div()
                    .ml(px(left_margin))
                    .w(px(css_w))
                    .h(px(css_h))
                    .flex_shrink_0()
                    .bg(gpui::hsla(0.0, 0.0, 1.0, 0.03)),
            );
            continue;
        }

        let slot = pdf.get_page_slot(page_idx, scale_factor);
        let page_el = match slot {
            PageRenderSlot::Exact {
                width,
                height,
                image,
            } => {
                // Exact 1:1 physical device pixel sizing + Fill (zero ObjectFit aspect drift).
                let exact_w = width as f32 / scale_factor;
                let exact_h = height as f32 / scale_factor;
                img(image)
                    .w(px(exact_w))
                    .h(px(exact_h))
                    .object_fit(gpui::ObjectFit::Fill)
                    .into_any_element()
            }
            PageRenderSlot::Fallback(image) => img(image)
                .w(px(css_w))
                .h(px(css_h))
                .object_fit(gpui::ObjectFit::Fill)
                .into_any_element(),
            PageRenderSlot::Loading => div()
                .w(px(css_w))
                .h(px(css_h))
                .bg(paper_bg)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(gpui::hsla(0.0, 0.0, 0.5, 0.35))
                .child(format!("Page {}", page_idx + 1))
                .into_any_element(),
        };

        page_stack = page_stack.child(
            div()
                .ml(px(left_margin))
                .flex_shrink_0()
                .bg(paper_bg)
                .shadow_lg()
                .child(page_el),
        );
    }

    let page_canvas = div()
        .relative()
        .flex_1()
        .min_w_0()
        .h_full()
        .bg(reading_mode.canvas_backdrop())
        .child(page_stack)
        .child(
            Scrollbar::new(&pdf.canvas_scroll)
                .axis(ScrollbarAxis::Both)
                .mode(ScrollbarMode::Always)
                .styles(dark_scrollbar_styles),
        );

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(toolbar)
        .children(find_bar)
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .flex_row()
                .children(sidebar)
                .child(page_canvas),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn pdf_tool_btn(
    id: &'static str,
    icon: &'static str,
    active: bool,
    accent: gpui::Hsla,
    fg: gpui::Hsla,
    hover: gpui::Hsla,
    active_bg: gpui::Hsla,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .size(px(30.0))
        .rounded(px(8.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .bg(if active {
            active_bg
        } else {
            gpui::hsla(0.0, 0.0, 0.0, 0.0)
        })
        .hover(move |s| s.bg(if active { active_bg } else { hover }))
        .on_click(on_click)
        .child(icon_svg(icon, 15.0, if active { accent } else { fg }))
}
