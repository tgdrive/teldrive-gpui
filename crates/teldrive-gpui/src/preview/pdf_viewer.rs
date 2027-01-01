//! Native PDF reader powered by `pdfcraft-render` with a custom GPUI UI
//! matching `teldrive/ui/src/components/viewers/pdfjs-reader.tsx`.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use gpui::{
    AnyElement, Context, Entity, Focusable as _, FontWeight, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement, RenderImage, ScrollDelta, ScrollEvent, ScrollHandle,
    StatefulInteractiveElement as _, Styled, StyledImage as _, Window, div, img, point,
    prelude::FluentBuilder as _, px,
};
use gpui_base::{Scrollbar, ScrollbarAxis, ScrollbarMode};
use heroui_components::{ActiveHeroTheme as _, Button, HeroSize, Input, InputState, Sizable as _};
use pdfcraft_render::{
    DocInfo, OpenError, OutlineItem, PageRenderer, PageText, ReadingColors, ReadingParams,
    RenderConfig, RenderRequest, RequestKind, effective_scale,
};
use smallvec::smallvec;

use crate::TeldriveApp;
use crate::assets::{icon_svg, icons};

const MAX_PAGE_CACHE: usize = 16;
const MAX_THUMB_CACHE: usize = 48;
const MAX_SEARCH_PAGES: usize = 250;
const PDF_PT_TO_CSS_PX: f32 = 96.0 / 72.0;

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

struct PdfRenderCache {
    renderer: Option<PageRenderer>,
    pages: HashMap<PageCacheKey, (u64, Arc<RenderImage>)>,
    thumbs: HashMap<(usize, PdfReadingMode, u32), Arc<RenderImage>>,
    text: HashMap<usize, Arc<PageText>>,
    seq: u64,
}

impl Default for PdfRenderCache {
    fn default() -> Self {
        Self {
            renderer: None,
            pages: HashMap::new(),
            thumbs: HashMap::new(),
            text: HashMap::new(),
            seq: 0,
        }
    }
}

pub struct PdfViewerState {
    pub bytes: Option<Arc<Vec<u8>>>,
    pub doc_info: Option<DocInfo>,
    pub password: Option<Arc<str>>,
    pub needs_password: bool,
    pub password_error: Option<String>,
    pub error: Option<String>,
    pub current_page: usize,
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
    cache: Mutex<PdfRenderCache>,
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
            zoom: 1.15,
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
            cache: Mutex::new(PdfRenderCache::default()),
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
                self.sidebar_tab = if has_outline {
                    Some(PdfSidebarTab::Outline)
                } else {
                    None
                };
                self.reset_canvas_scroll();
                self.rebuild_renderer();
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
        let cfg = RenderConfig {
            password: self.password.clone(),
            reading_colors: self.reading_mode.to_reading_colors(),
            ..Default::default()
        }
        .on_screen();
        let renderer = PageRenderer::new(bytes, cfg);
        if let Ok(mut guard) = self.cache.lock() {
            guard.renderer = Some(renderer);
            guard.pages.clear();
            guard.thumbs.clear();
        }
    }

    pub fn page_count(&self) -> usize {
        self.doc_info.as_ref().map(|d| d.pages.len()).unwrap_or(0)
    }

    pub fn reset_canvas_scroll(&self) {
        self.canvas_scroll.set_offset(point(px(0.0), px(0.0)));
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
        if target != self.current_page {
            self.current_page = target;
            self.reset_canvas_scroll();
        }
    }

    pub fn prev_page(&mut self) {
        if self.current_page > 0 {
            self.current_page -= 1;
            self.reset_canvas_scroll();
        }
    }

    pub fn next_page(&mut self) {
        let count = self.page_count();
        if self.current_page + 1 < count {
            self.current_page += 1;
            self.reset_canvas_scroll();
        }
    }

    pub fn zoom_in(&mut self) {
        self.zoom = (self.zoom + 0.15).min(3.0);
    }

    pub fn zoom_out(&mut self) {
        self.zoom = (self.zoom - 0.15).max(0.45);
    }

    pub fn reset_zoom(&mut self) {
        self.zoom = 1.0;
    }

    pub fn fit_width(&mut self) {
        if let Some(page) = self
            .doc_info
            .as_ref()
            .and_then(|d| d.pages.get(self.current_page))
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
            self.zoom = 1.15;
        }
    }

    pub fn rotate_cw(&mut self) {
        self.rotation_deg = (self.rotation_deg + 90) % 360;
    }

    pub fn rotate_ccw(&mut self) {
        self.rotation_deg = (self.rotation_deg + 270) % 360;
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
        let Ok(mut guard) = self.cache.lock() else {
            return;
        };

        for page_idx in 0..total_pages {
            let page_text = if let Some(cached) = guard.text.get(&page_idx) {
                Some(cached.clone())
            } else if let Some(ref mut renderer) = guard.renderer {
                let rendered = renderer.render(RenderRequest {
                    page: page_idx,
                    kind: RequestKind::Text,
                    tile: None,
                    scale: 1.0,
                    tag: 0,
                    preview: false,
                });
                if let Some(t) = rendered.text {
                    guard.text.insert(page_idx, t.clone());
                    Some(t)
                } else {
                    None
                }
            } else {
                None
            };

            if let Some(t) = page_text {
                let hits = t.find(&needle).len();
                if hits > 0 {
                    self.find_matches.push((page_idx, hits));
                }
            }
        }

        if let Some(&(first_page, _)) = self.find_matches.first() {
            self.current_page = first_page;
            self.reset_canvas_scroll();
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
            self.current_page = page_idx;
            self.reset_canvas_scroll();
        }
    }

    pub fn total_find_hits(&self) -> usize {
        self.find_matches.iter().map(|(_, hits)| *hits).sum()
    }

    pub fn current_page_hits(&self) -> usize {
        self.find_matches
            .iter()
            .find(|(p, _)| *p == self.current_page)
            .map(|(_, hits)| *hits)
            .unwrap_or(0)
    }

    fn render_page_image(&self, page: usize, scale_factor: f32) -> Option<Arc<RenderImage>> {
        let (pw, ph) = self
            .doc_info
            .as_ref()
            .and_then(|d| d.pages.get(page))
            .map(|p| (p.width, p.height))
            .unwrap_or((612.0, 792.0));

        // Supersample at full HiDPI device pixel ratio (minimum 1.5x for crisp text),
        // bounded safely by pdfcraft_render's built-in effective_scale cap.
        let desired_scale = self.zoom * PDF_PT_TO_CSS_PX * scale_factor.max(1.5);
        let render_scale = effective_scale(pw, ph, desired_scale).max(0.75);
        let key = PageCacheKey {
            page,
            scale_q100: (render_scale * 100.0).round() as u32,
            rotation_deg: self.rotation_deg,
            mode: self.reading_mode,
        };

        let mut guard = self.cache.lock().ok()?;
        guard.seq += 1;
        let seq = guard.seq;
        if let Some(entry) = guard.pages.get_mut(&key) {
            entry.0 = seq;
            return Some(entry.1.clone());
        }

        let rendered = {
            let renderer = guard.renderer.as_mut()?;
            renderer.render(RenderRequest {
                page,
                kind: RequestKind::Pixels,
                tile: None,
                scale: render_scale,
                tag: seq,
                preview: false,
            })
        };

        if rendered.error.is_some() || rendered.width == 0 || rendered.height == 0 {
            return None;
        }

        let img_arc = rgba_to_render_image(
            rendered.width,
            rendered.height,
            &rendered.rgba,
            self.rotation_deg,
        )?;

        if guard.pages.len() >= MAX_PAGE_CACHE
            && let Some(oldest_key) = guard
                .pages
                .iter()
                .min_by_key(|(_, (s, _))| *s)
                .map(|(k, _)| *k)
        {
            guard.pages.remove(&oldest_key);
        }
        guard.pages.insert(key, (seq, img_arc.clone()));
        Some(img_arc)
    }

    fn render_thumb_image(&self, page: usize, scale_factor: f32) -> Option<Arc<RenderImage>> {
        let thumb_scale = (0.30 * scale_factor.max(1.25)).clamp(0.35, 0.85);
        let scale_q100 = (thumb_scale * 100.0).round() as u32;
        let key = (page, self.reading_mode, scale_q100);
        let mut guard = self.cache.lock().ok()?;
        if let Some(cached) = guard.thumbs.get(&key) {
            return Some(cached.clone());
        }
        let rendered = {
            let renderer = guard.renderer.as_mut()?;
            renderer.render(RenderRequest {
                page,
                kind: RequestKind::Pixels,
                tile: None,
                scale: thumb_scale,
                tag: 0,
                preview: true,
            })
        };
        if rendered.error.is_some() || rendered.width == 0 || rendered.height == 0 {
            return None;
        }
        let img_arc = rgba_to_render_image(rendered.width, rendered.height, &rendered.rgba, 0)?;
        if guard.thumbs.len() >= MAX_THUMB_CACHE {
            guard.thumbs.clear();
        }
        guard.thumbs.insert(key, img_arc.clone());
        Some(img_arc)
    }
}

fn rgba_to_render_image(
    width: u32,
    height: u32,
    rgba_bytes: &[u8],
    rotation_deg: u16,
) -> Option<Arc<RenderImage>> {
    let mut img_buf = image::RgbaImage::from_raw(width, height, rgba_bytes.to_vec())?;
    img_buf = match rotation_deg % 360 {
        90 => image::imageops::rotate90(&img_buf),
        180 => image::imageops::rotate180(&img_buf),
        270 => image::imageops::rotate270(&img_buf),
        _ => img_buf,
    };
    // GPUI RenderImage expects BGRA byte order.
    for pixel in img_buf.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(smallvec![image::Frame::new(
        img_buf
    )])))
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
    let current_page = pdf.current_page.min(page_count.saturating_sub(1));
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

    // 5. Optional Left Sidebar (Collapsible Outline or HiDPI Thumbnails) with Visible Scrollbar
    let sidebar = sidebar_tab.map(|tab| {
        let mut list = div()
            .id("pdf-sidebar-scroll")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&pdf.sidebar_scroll)
            .p(px(10.0))
            .pr(px(14.0))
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
                    let thumb = pdf.render_thumb_image(page_idx, scale_factor);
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
                    .child(Scrollbar::vertical(&pdf.sidebar_scroll).mode(ScrollbarMode::Always)),
            )
    });

    // 6. Main Page Viewport (Crisp HiDPI + Visible Dual Scrollbars + Ctrl+Wheel Zoom)
    let page_image = pdf.render_page_image(current_page, scale_factor);
    let (disp_w, disp_h) = info
        .pages
        .get(current_page)
        .map(|p| {
            let (pw, ph) = if pdf.rotation_deg % 180 == 90 {
                (p.height, p.width)
            } else {
                (p.width, p.height)
            };
            (
                (pw * PDF_PT_TO_CSS_PX * pdf.zoom).max(160.0),
                (ph * PDF_PT_TO_CSS_PX * pdf.zoom).max(160.0),
            )
        })
        .unwrap_or((720.0, 960.0));

    let page_canvas = div()
        .relative()
        .flex_1()
        .min_w_0()
        .h_full()
        .bg(reading_mode.canvas_backdrop())
        .child(
            div()
                .id("pdf-page-canvas")
                .size_full()
                .overflow_scroll()
                .track_scroll(&pdf.canvas_scroll)
                .p(px(28.0))
                .flex()
                .flex_col()
                .items_center()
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
                        }
                    }
                })
                .child(
                    div()
                        .rounded(px(6.0))
                        .overflow_hidden()
                        .shadow_lg()
                        .border_1()
                        .border_color(gpui::hsla(0.0, 0.0, 1.0, 0.12))
                        .child(match page_image {
                            Some(render_img) => img(render_img)
                                .w(px(disp_w))
                                .h(px(disp_h))
                                .object_fit(gpui::ObjectFit::Contain)
                                .into_any_element(),
                            None => div()
                                .w(px(disp_w))
                                .h(px(disp_h))
                                .bg(c.surface)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(13.0))
                                .text_color(c.muted)
                                .child("Rendering page…")
                                .into_any_element(),
                        }),
                ),
        )
        .child(
            Scrollbar::new(&pdf.canvas_scroll)
                .axis(ScrollbarAxis::Both)
                .mode(ScrollbarMode::Always),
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
