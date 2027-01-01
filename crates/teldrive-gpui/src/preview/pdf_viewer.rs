//! Native PDF reader powered by `pdfcraft-render` (Phase 4).

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, div, px};
use heroui_components::ActiveHeroTheme as _;

use crate::TeldriveApp;

#[derive(Default)]
pub struct PdfViewerState {
    pub loading: bool,
    pub error: Option<String>,
}

impl PdfViewerState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load_bytes(&mut self, _bytes: Vec<u8>) {
        self.loading = false;
    }
}

pub fn render_pdf_viewer(
    _app: &TeldriveApp,
    _window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let c = cx.hero_theme().colors;
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .text_size(px(14.0))
                .text_color(c.muted)
                .child("Initializing PDF engine…"),
        )
        .into_any_element()
}
