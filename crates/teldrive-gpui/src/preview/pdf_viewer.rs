//! Native PDF reader powered by `pdfcraft-render` with a custom GPUI UI
//! matching `teldrive/ui/src/components/viewers/pdfjs-reader.tsx`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gpui::{
    AnyElement, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement,
    RenderImage, StatefulInteractiveElement as _, Styled, StyledImage as _, Window, div, img,
    prelude::FluentBuilder as _, px,
};
use heroui_components::{ActiveHeroTheme as _, Button, HeroSize, Input, InputState, Sizable as _};
use pdfcraft_render::{
    DocInfo, OpenError, OutlineItem, PageRenderer, PageText, ReadingColors, ReadingParams,
    RenderConfig, RenderRequest, RequestKind,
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
    Sepia,
    Dark,
    HighContrast,
}

impl PdfReadingMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Sepia => "Sepia",
            Self::Dark => "Dark",
            Self::HighContrast => "Contrast",
        }
    }

    pub fn to_reading_colors(self) -> ReadingColors {
        match self {
            Self::Original => ReadingColors::default(),
            Self::Sepia => ReadingColors {
                params: Some(ReadingParams {
                    text: [0x3b, 0x2f, 0x1e],
                    background: [0xf4, 0xec, 0xd8],
                    only_black: false,
                    line_art: true,
                }),
            },
            Self::Dark => ReadingColors {
                params: Some(ReadingParams {
                    text: [0xe4, 0xe4, 0xe7],
                    background: [0x14, 0x15, 0x19],
                    only_black: false,
                    line_art: true,
                }),
            },
            Self::HighContrast => ReadingColors::WHITE_ON_BLACK,
        }
    }

    pub fn canvas_backdrop(self) -> gpui::Hsla {
        match self {
            Self::Original => gpui::hsla(0.62, 0.08, 0.09, 1.0),
            Self::Sepia => gpui::hsla(0.11, 0.22, 0.14, 1.0),
            Self::Dark => gpui::hsla(0.64, 0.10, 0.06, 1.0),
            Self::HighContrast => gpui::hsla(0.0, 0.0, 0.02, 1.0),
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
    thumbs: HashMap<(usize, PdfReadingMode), Arc<RenderImage>>,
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
    pub find_open: bool,
    pub find_query: String,
    /// `(page_index, hit_count_on_page)`
    pub find_matches: Vec<(usize, usize)>,
    pub find_cursor: usize,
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
            find_open: false,
            find_query: String::new(),
            find_matches: Vec::new(),
            find_cursor: 0,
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
        self.find_query.clear();
        self.find_matches.clear();
        self.find_cursor = 0;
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

    pub fn go_to_page(&mut self, page: usize) {
        let count = self.page_count();
        if count == 0 {
            return;
        }
        self.current_page = page.min(count - 1);
    }

    pub fn prev_page(&mut self) {
        if self.current_page > 0 {
            self.current_page -= 1;
        }
    }

    pub fn next_page(&mut self) {
        let count = self.page_count();
        if self.current_page + 1 < count {
            self.current_page += 1;
        }
    }

    pub fn zoom_in(&mut self) {
        self.zoom = (self.zoom + 0.20).min(3.0);
    }

    pub fn zoom_out(&mut self) {
        self.zoom = (self.zoom - 0.20).max(0.5);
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
            self.zoom = (820.0 / css_w).clamp(0.5, 2.5);
        } else {
            self.zoom = 1.15;
        }
    }

    pub fn rotate_cw(&mut self) {
        self.rotation_deg = (self.rotation_deg + 90) % 360;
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

    fn render_page_image(&self, page: usize) -> Option<Arc<RenderImage>> {
        let render_scale = (self.zoom * PDF_PT_TO_CSS_PX * 1.25).clamp(0.75, 3.5);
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

    fn render_thumb_image(&self, page: usize) -> Option<Arc<RenderImage>> {
        let key = (page, self.reading_mode);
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
                scale: 0.28,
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

pub fn render_pdf_viewer(
    app: &TeldriveApp,
    find_input: &Entity<InputState>,
    password_input: &Entity<InputState>,
    _window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let c = cx.hero_theme().colors;
    let entity = cx.entity().clone();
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
                                        move |_, _, cx| {
                                            let pwd =
                                                pass_input_for_btn.read(cx).value().to_string();
                                            entity.update(cx, |this, cx| {
                                                if let Some(ref mut p) = this.preview {
                                                    p.pdf.unlock_with_password(pwd);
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
        // Right: Reading color themes + Find toggle
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .children(
                    [
                        PdfReadingMode::Original,
                        PdfReadingMode::Sepia,
                        PdfReadingMode::Dark,
                        PdfReadingMode::HighContrast,
                    ]
                    .into_iter()
                    .map(|mode| {
                        let active = reading_mode == mode;
                        let entity = entity.clone();
                        div()
                            .id(("pdf-mode", mode as usize))
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(8.0))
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
                    }),
                )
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
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if let Some(ref mut p) = this.preview {
                                    p.pdf.toggle_find();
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

    // 5. Optional Left Sidebar (Outline or Thumbnails)
    let sidebar = sidebar_tab.map(|tab| {
        let mut panel = div()
            .id("pdf-sidebar")
            .w(px(252.0))
            .h_full()
            .bg(gpui::hsla(0.0, 0.0, 0.07, 0.95))
            .border_r_1()
            .border_color(bar_border)
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .p(px(10.0))
            .gap(px(4.0));

        match tab {
            PdfSidebarTab::Outline => {
                if info.outline.is_empty() {
                    panel = panel.child(
                        div()
                            .p(px(14.0))
                            .text_size(px(12.5))
                            .text_color(muted)
                            .child("No table of contents in this PDF."),
                    );
                } else {
                    let mut rows = Vec::new();
                    flatten_outline(&info.outline, 0, &mut rows);
                    for (idx, (depth, title, target_page)) in rows.into_iter().enumerate() {
                        let is_active = target_page == Some(current_page);
                        let entity = entity.clone();
                        panel = panel.child(
                            div()
                                .id(("pdf-outline-item", idx))
                                .pl(px(10.0 + (depth.min(5) as f32) * 14.0))
                                .pr(px(8.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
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
                                .justify_between()
                                .gap(px(6.0))
                                .on_click(move |_, _, cx| {
                                    if let Some(p_idx) = target_page {
                                        entity.update(cx, |this, cx| {
                                            if let Some(ref mut p) = this.preview {
                                                p.pdf.go_to_page(p_idx);
                                                cx.notify();
                                            }
                                        });
                                    }
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(12.5))
                                        .text_color(if is_active { c.accent } else { fg })
                                        .child(title),
                                )
                                .when_some(target_page, |d, p_idx| {
                                    d.child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(muted)
                                            .child(format!("{}", p_idx + 1)),
                                    )
                                }),
                        );
                    }
                }
            }
            PdfSidebarTab::Thumbnails => {
                // Render a responsive window of up to 24 thumbnails centered around current_page
                let window_start = current_page.saturating_sub(8);
                let window_end = (window_start + 24).min(page_count);
                for page_idx in window_start..window_end {
                    let is_active = page_idx == current_page;
                    let thumb = pdf.render_thumb_image(page_idx);
                    let label = info
                        .pages
                        .get(page_idx)
                        .map(|p| p.label.clone())
                        .unwrap_or_else(|| format!("{}", page_idx + 1));
                    let entity = entity.clone();

                    panel = panel.child(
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
                            .on_click(move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    if let Some(ref mut p) = this.preview {
                                        p.pdf.go_to_page(page_idx);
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
            }
        }

        panel
    });

    // 6. Main Page Viewport
    let page_image = pdf.render_page_image(current_page);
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
        .id("pdf-page-canvas")
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_scroll()
        .bg(reading_mode.canvas_backdrop())
        .p(px(28.0))
        .flex()
        .flex_col()
        .items_center()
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

fn flatten_outline(
    items: &[OutlineItem],
    depth: usize,
    out: &mut Vec<(usize, String, Option<usize>)>,
) {
    for item in items {
        out.push((depth, item.title.clone(), item.page));
        if !item.children.is_empty() && depth < 6 {
            flatten_outline(&item.children, depth + 1, out);
        }
    }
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
