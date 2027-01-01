//! Scrollable Code & Text Viewer with lightweight syntax coloring, line numbers,
//! word-wrap toggle, copy-to-clipboard, and in-file search.

use gpui::{
    AnyElement, ClipboardItem, Context, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_base::{Scrollbar, ScrollbarAxis, ScrollbarMode};
use heroui_components::{ActiveHeroTheme as _, Button, HeroSize, Input, InputState, Sizable as _};

use crate::TeldriveApp;
// icons not needed in code_viewer

pub const MAX_TEXT_PREVIEW_BYTES: usize = 1_500_000;

#[derive(Default)]
pub struct CodeViewerState {
    pub raw_text: String,
    pub lines: Vec<String>,
    pub language: &'static str,
    pub truncated: bool,
    pub word_wrap: bool,
    pub show_line_numbers: bool,
    pub find_open: bool,
    pub find_query: String,
    pub find_matches: Vec<usize>,
    pub find_cursor: usize,
    pub scroll_handle: ScrollHandle,
}

impl CodeViewerState {
    pub fn new() -> Self {
        Self {
            show_line_numbers: true,
            ..Self::default()
        }
    }

    pub fn load_text(&mut self, file_name: &str, bytes: &[u8], total_size: Option<i64>) {
        let text = String::from_utf8_lossy(bytes).into_owned();
        self.truncated = total_size
            .map(|s| s > bytes.len() as i64)
            .unwrap_or(false);
        self.language = detect_language(file_name);
        self.lines = text.lines().map(str::to_string).collect();
        self.raw_text = text;
        self.find_matches.clear();
        self.find_cursor = 0;
        if !self.find_query.is_empty() {
            self.recompute_matches();
        }
    }

    pub fn set_find_query(&mut self, query: String) {
        self.find_query = query;
        self.recompute_matches();
    }

    fn recompute_matches(&mut self) {
        self.find_matches.clear();
        self.find_cursor = 0;
        let q = self.find_query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return;
        }
        for (idx, line) in self.lines.iter().enumerate() {
            if line.to_ascii_lowercase().contains(&q) {
                self.find_matches.push(idx);
            }
        }
    }

    pub fn next_match(&mut self) {
        if !self.find_matches.is_empty() {
            self.find_cursor = (self.find_cursor + 1) % self.find_matches.len();
        }
    }

    pub fn prev_match(&mut self) {
        if !self.find_matches.is_empty() {
            self.find_cursor = if self.find_cursor == 0 {
                self.find_matches.len() - 1
            } else {
                self.find_cursor - 1
            };
        }
    }
}

pub fn detect_language(file_name: &str) -> &'static str {
    let lower = file_name.to_ascii_lowercase();
    if lower.ends_with(".rs") {
        "Rust"
    } else if lower.ends_with(".ts") || lower.ends_with(".tsx") {
        "TypeScript"
    } else if lower.ends_with(".js") || lower.ends_with(".jsx") || lower.ends_with(".mjs") {
        "JavaScript"
    } else if lower.ends_with(".py") {
        "Python"
    } else if lower.ends_with(".go") {
        "Go"
    } else if lower.ends_with(".json") {
        "JSON"
    } else if lower.ends_with(".yaml") || lower.ends_with(".yml") {
        "YAML"
    } else if lower.ends_with(".toml") {
        "TOML"
    } else if lower.ends_with(".md") || lower.ends_with(".markdown") {
        "Markdown"
    } else if lower.ends_with(".sh") || lower.ends_with(".bash") || lower.ends_with(".zsh") {
        "Shell"
    } else if lower.ends_with(".sql") {
        "SQL"
    } else if lower.ends_with(".html") || lower.ends_with(".htm") || lower.ends_with(".xml") {
        "HTML / XML"
    } else if lower.ends_with(".css") || lower.ends_with(".scss") {
        "CSS"
    } else if lower.ends_with(".nix") {
        "Nix"
    } else if lower.ends_with(".c") || lower.ends_with(".h") || lower.ends_with(".cpp") {
        "C / C++"
    } else {
        "Plain Text"
    }
}

fn line_tint(line: &str, lang: &str, default_fg: Hsla, muted: Hsla, accent: Hsla) -> Hsla {
    let trimmed = line.trim_start();
    if trimmed.is_empty() {
        return default_fg;
    }
    if trimmed.starts_with("//")
        || trimmed.starts_with("/*")
        || trimmed.starts_with('*')
        || (matches!(lang, "Python" | "Shell" | "YAML" | "TOML" | "Nix") && trimmed.starts_with('#'))
        || (lang == "SQL" && trimmed.starts_with("--"))
    {
        return muted;
    }
    if lang == "Markdown" && trimmed.starts_with('#') {
        return accent;
    }
    if trimmed.starts_with("fn ")
        || trimmed.starts_with("pub fn ")
        || trimmed.starts_with("async fn ")
        || trimmed.starts_with("struct ")
        || trimmed.starts_with("pub struct ")
        || trimmed.starts_with("enum ")
        || trimmed.starts_with("impl ")
        || trimmed.starts_with("def ")
        || trimmed.starts_with("class ")
        || trimmed.starts_with("function ")
        || trimmed.starts_with("export ")
        || trimmed.starts_with("func ")
        || trimmed.starts_with("type ")
        || trimmed.starts_with("interface ")
    {
        return accent;
    }
    default_fg
}

pub fn render_code_viewer(
    app: &TeldriveApp,
    find_input: &gpui::Entity<InputState>,
    _window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let theme = cx.hero_theme();
    let c = theme.colors;
    let entity = cx.entity().clone();
    let Some(preview) = app.preview.as_ref() else {
        return div().into_any_element();
    };
    let st = &preview.code;

    let surface_bg = c.surface;
    let bar_bg = c.surface_secondary;
    let match_bg = gpui::hsla(c.accent.h, c.accent.s, c.accent.l, 0.16);
    let active_match_bg = gpui::hsla(c.accent.h, c.accent.s, c.accent.l, 0.34);
    let active_line = st.find_matches.get(st.find_cursor).copied();

    // Limit rendered DOM lines to 4,000 for smooth 60fps scrolling on huge logs.
    let render_cap = st.lines.len().min(4000);

    let toolbar = div()
        .h(px(42.0))
        .px(px(14.0))
        .bg(bar_bg)
        .border_b_1()
        .border_color(c.border)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded(px(6.0))
                        .bg(c.surface_tertiary)
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c.foreground)
                        .child(st.language),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(c.muted)
                        .child(format!("{} lines", st.lines.len())),
                )
                .when(st.truncated, |d| {
                    d.child(
                        div()
                            .text_size(px(11.0))
                            .text_color(c.warning)
                            .child("(preview truncated at 1.5 MB)"),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .when(st.find_open, |d| {
                    let count_str = if st.find_query.trim().is_empty() {
                        String::new()
                    } else if st.find_matches.is_empty() {
                        "0 / 0".to_string()
                    } else {
                        format!("{} / {}", st.find_cursor + 1, st.find_matches.len())
                    };
                    d.child(
                        div()
                            .w(px(200.0))
                            .child(Input::new(find_input)),
                    )
                    .when(!count_str.is_empty(), |r| {
                        r.child(
                            div()
                                .text_size(px(11.0))
                                .text_color(c.muted)
                                .child(count_str),
                        )
                    })
                    .child(
                        Button::new("code-find-prev")
                            .label("↑")
                            .ghost()
                            .with_size(HeroSize::Sm)
                            .on_click({
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        if let Some(ref mut p) = this.preview {
                                            p.code.prev_match();
                                            cx.notify();
                                        }
                                    });
                                }
                            }),
                    )
                    .child(
                        Button::new("code-find-next")
                            .label("↓")
                            .ghost()
                            .with_size(HeroSize::Sm)
                            .on_click({
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        if let Some(ref mut p) = this.preview {
                                            p.code.next_match();
                                            cx.notify();
                                        }
                                    });
                                }
                            }),
                    )
                })
                .child(
                    Button::new("code-toggle-find")
                        .label("Find")
                        .ghost()
                        .with_size(HeroSize::Sm)
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    if let Some(ref mut p) = this.preview {
                                        p.code.find_open = !p.code.find_open;
                                        cx.notify();
                                    }
                                });
                            }
                        }),
                )
                .child(
                    Button::new("code-toggle-wrap")
                        .label(if st.word_wrap { "Wrap: On" } else { "Wrap: Off" })
                        .ghost()
                        .with_size(HeroSize::Sm)
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    if let Some(ref mut p) = this.preview {
                                        p.code.word_wrap = !p.code.word_wrap;
                                        cx.notify();
                                    }
                                });
                            }
                        }),
                )
                .child(
                    Button::new("code-toggle-lines")
                        .label(if st.show_line_numbers {
                            "Lines: On"
                        } else {
                            "Lines: Off"
                        })
                        .ghost()
                        .with_size(HeroSize::Sm)
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    if let Some(ref mut p) = this.preview {
                                        p.code.show_line_numbers = !p.code.show_line_numbers;
                                        cx.notify();
                                    }
                                });
                            }
                        }),
                )
                .child(
                    Button::new("code-copy-all")
                        .label("Copy")
                        .secondary()
                        .with_size(HeroSize::Sm)
                        .with_size(HeroSize::Sm)
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    if let Some(ref p) = this.preview {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            p.code.raw_text.clone(),
                                        ));
                                        this.set_toast("Copied file content to clipboard", cx);
                                    }
                                });
                            }
                        }),
                ),
        );

    let mut body = div()
        .id("code-viewer-scroll")
        .size_full()
        .overflow_scroll()
        .track_scroll(&st.scroll_handle)
        .p(px(14.0))
        .pr(px(18.0))
        .flex()
        .flex_col()
        .gap(px(1.0));

    let q_lower = st.find_query.trim().to_ascii_lowercase();
    for (idx, line) in st.lines.iter().take(render_cap).enumerate() {
        let is_match = !q_lower.is_empty() && line.to_ascii_lowercase().contains(&q_lower);
        let is_active = active_line == Some(idx);
        let fg = line_tint(line, st.language, c.foreground, c.muted, c.accent);
        body = body.child(
            div()
                .id(SharedString::from(format!("code-line-{idx}")))
                .w_full()
                .px(px(6.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .when(is_active, |d| d.bg(active_match_bg))
                .when(!is_active && is_match, |d| d.bg(match_bg))
                .flex()
                .flex_row()
                .items_start()
                .gap(px(12.0))
                .when(st.show_line_numbers, |d| {
                    d.child(
                        div()
                            .w(px(46.0))
                            .flex_shrink_0()
                            .text_size(px(12.0))
                            .text_color(c.muted)
                            .child(format!("{:>5}", idx + 1)),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.5))
                        .text_color(fg)
                        .when(!st.word_wrap, |d| d.whitespace_nowrap())
                        .child(if line.is_empty() {
                            " ".to_string()
                        } else {
                            line.clone()
                        }),
                ),
        );
    }

    if st.lines.len() > render_cap {
        body = body.child(
            div()
                .mt(px(12.0))
                .text_size(px(12.0))
                .text_color(c.muted)
                .child(format!(
                    "Showing first {render_cap} of {} lines. Download file to inspect all lines.",
                    st.lines.len()
                )),
        );
    }

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .p(px(16.0))
        .flex()
        .flex_col()
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .rounded(px(14.0))
                .bg(surface_bg)
                .border_1()
                .border_color(c.border)
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(toolbar)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .child(body)
                        .child(
                            Scrollbar::new(&st.scroll_handle)
                                .axis(ScrollbarAxis::Both)
                                .mode(ScrollbarMode::Always)
                                .styles(|s| {
                                    s.track(|t| {
                                        t.bg(gpui::hsla(
                                            c.foreground.h,
                                            c.foreground.s,
                                            c.foreground.l,
                                            0.07,
                                        ))
                                        .width(px(12.0))
                                    })
                                    .thumb(|t| {
                                        t.bg(gpui::hsla(
                                            c.foreground.h,
                                            c.foreground.s,
                                            c.foreground.l,
                                            0.35,
                                        ))
                                        .width(px(8.0))
                                        .inset(px(2.0))
                                        .radius(px(4.0))
                                        .min_length(px(36.0))
                                    })
                                    .thumb_hover(|t| {
                                        t.bg(gpui::hsla(
                                            c.foreground.h,
                                            c.foreground.s,
                                            c.foreground.l,
                                            0.55,
                                        ))
                                    })
                                    .thumb_active(|t| {
                                        t.bg(gpui::hsla(
                                            c.foreground.h,
                                            c.foreground.s,
                                            c.foreground.l,
                                            0.75,
                                        ))
                                    })
                                }),
                        ),
                ),
        )
        .into_any_element()
}
