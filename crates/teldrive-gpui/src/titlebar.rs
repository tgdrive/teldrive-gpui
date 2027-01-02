//! Zed-style integrated cross-platform titlebar for `teldrive-gpui`.
//!
//! - **macOS**: Keeps the native traffic-light buttons positioned inside the bar
//!   via `TitlebarOptions::traffic_light_position` and reserves left padding so
//!   title content never overlaps them.
//! - **Windows**: Renders Windows 11-style Minimize, Maximize/Restore, and Close
//!   buttons tagged with `WindowControlArea::Min / Max / Close` so native Win11
//!   Snap Layouts work on hover over Maximize.
//! - **Linux**: Renders client-side window controls only when the compositor
//!   requests `Decorations::Client` (e.g. GNOME Wayland); when `Decorations::Server`
//!   is active (SSD or tiling WM), omits the extra bar to avoid duplicate controls.

use gpui::{
    AnyElement, App, Decorations, Hsla, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement, StatefulInteractiveElement as _, Styled, Window, WindowControlArea, div,
    prelude::FluentBuilder as _, px,
};
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
use gpui::{CursorStyle, ResizeEdge};
use heroui_components::ActiveHeroTheme as _;

use crate::theme;

pub const TITLEBAR_HEIGHT: f32 = 34.0;

pub fn should_show_titlebar(window: &Window) -> bool {
    if window.is_fullscreen() {
        return false;
    }
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        true
    } else {
        matches!(window.window_decorations(), Decorations::Client { .. })
    }
}

pub fn render_titlebar(route_title: &str, window: &Window, cx: &App) -> Option<AnyElement> {
    if !should_show_titlebar(window) {
        return None;
    }

    let hero_theme = cx.hero_theme();
    let c = &hero_theme.colors;
    let bar_bg = theme::sidebar_bg(hero_theme.mode);
    let hover_bg = theme::default_hover_tint(c.default);
    let close_hover_bg: Hsla = gpui::rgb(0xe81123).into();
    let close_hover_fg: Hsla = gpui::rgb(0xffffff).into();

    let is_macos = cfg!(target_os = "macos");
    let is_windows = cfg!(target_os = "windows");
    let is_maximized = window.is_maximized();
    let controls = window.window_controls();
    let show_min = is_windows || controls.minimize;
    let show_max = is_windows || controls.maximize;
    let btn_w = if is_windows { 46.0 } else { 36.0 };

    let title_label = if route_title.is_empty() || route_title == "Teldrive" {
        "Teldrive".to_string()
    } else {
        format!("Teldrive — {route_title}")
    };

    let fg = c.foreground;
    let muted = c.muted;

    let mut bar = div()
        .id("app-titlebar")
        .w_full()
        .h(px(TITLEBAR_HEIGHT))
        .flex_shrink_0()
        .bg(bar_bg)
        .border_b_1()
        .border_color(c.border)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .window_control_area(WindowControlArea::Drag)
        .when(!is_windows, |d| {
            d.on_mouse_down(MouseButton::Left, |ev, window, _cx| {
                if ev.click_count == 2 {
                    #[cfg(target_os = "macos")]
                    window.titlebar_double_click();
                    #[cfg(not(target_os = "macos"))]
                    window.zoom_window();
                }
            })
        })
        .when(!is_macos && !is_windows, |d| {
            d.on_mouse_down(MouseButton::Right, |ev, window, _cx| {
                window.show_window_menu(ev.position);
            })
        });

    // Left / draggable title region
    bar = bar.child(
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .pl(px(if is_macos { 78.0 } else { 12.0 }))
            .pr(px(12.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(muted)
                    .truncate()
                    .child(title_label),
            ),
    );

    // Right window controls (Windows & Linux CSD; macOS uses native traffic lights)
    if !is_macos {
        let mut right = div()
            .h_full()
            .flex()
            .flex_row()
            .items_center()
            .flex_shrink_0();

        if show_min {
            right = right.child(
                div()
                    .id("titlebar-minimize")
                    .w(px(btn_w))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .window_control_area(WindowControlArea::Min)
                    .hover(move |s| s.bg(hover_bg))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, window, cx| {
                        cx.stop_propagation();
                        window.minimize_window();
                    })
                    .child(div().w(px(10.0)).h(px(1.25)).bg(fg)),
            );
        }

        if show_max {
            right = right.child(
                div()
                    .id("titlebar-maximize")
                    .w(px(btn_w))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .window_control_area(WindowControlArea::Max)
                    .hover(move |s| s.bg(hover_bg))
                    .when(!is_windows, |d| {
                        d.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(|_, window, cx| {
                                cx.stop_propagation();
                                window.zoom_window();
                            })
                    })
                    .child(if is_maximized {
                        // Restore icon (overlapping squares)
                        div()
                            .relative()
                            .w(px(10.0))
                            .h(px(10.0))
                            .child(
                                div()
                                    .absolute()
                                    .top(px(0.0))
                                    .right(px(0.0))
                                    .w(px(8.0))
                                    .h(px(8.0))
                                    .border_1()
                                    .border_color(fg),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .bottom(px(0.0))
                                    .left(px(0.0))
                                    .w(px(8.0))
                                    .h(px(8.0))
                                    .bg(bar_bg)
                                    .border_1()
                                    .border_color(fg),
                            )
                    } else {
                        // Maximize icon (single crisp square)
                        div()
                            .w(px(10.0))
                            .h(px(10.0))
                            .border_1()
                            .border_color(fg)
                    }),
            );
        }

        right = right.child(
            div()
                .id("titlebar-close")
                .w(px(btn_w))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .window_control_area(WindowControlArea::Close)
                .text_color(fg)
                .hover(move |s| s.bg(close_hover_bg).text_color(close_hover_fg))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(|_, window, cx| {
                    cx.stop_propagation();
                    window.remove_window();
                })
                .child(div().text_size(px(13.0)).line_height(px(13.0)).child("×")),
        );

        bar = bar.child(right);
    }

    Some(bar.into_any_element())
}

/// Renders invisible edge and corner drag-resize strips on Linux/BSD when
/// client-side decorations (`Decorations::Client`) are active. Returns `None`
/// on macOS, Windows, fullscreen/maximized windows, or server-decorated/tiling
/// compositors (such as Niri).
pub fn render_resize_handles(window: &Window) -> Option<AnyElement> {
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    {
        let _ = window;
        None
    }
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    {
        if window.is_fullscreen()
            || window.is_maximized()
            || !matches!(window.window_decorations(), Decorations::Client { .. })
        {
            return None;
        }
        let edge_px = px(5.0);
        let corner_px = px(10.0);

        let handle = |edge: ResizeEdge, cursor: CursorStyle| {
            div()
                .absolute()
                .cursor(cursor)
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    window.start_window_resize(edge);
                })
        };

        Some(
            div()
                .absolute()
                .inset_0()
                // Edges
                .child(
                    handle(ResizeEdge::Top, CursorStyle::ResizeUpDown)
                        .top_0()
                        .left(corner_px)
                        .right(corner_px)
                        .h(edge_px),
                )
                .child(
                    handle(ResizeEdge::Bottom, CursorStyle::ResizeUpDown)
                        .bottom_0()
                        .left(corner_px)
                        .right(corner_px)
                        .h(edge_px),
                )
                .child(
                    handle(ResizeEdge::Left, CursorStyle::ResizeLeftRight)
                        .left_0()
                        .top(corner_px)
                        .bottom(corner_px)
                        .w(edge_px),
                )
                .child(
                    handle(ResizeEdge::Right, CursorStyle::ResizeLeftRight)
                        .right_0()
                        .top(corner_px)
                        .bottom(corner_px)
                        .w(edge_px),
                )
                // Corners
                .child(
                    handle(ResizeEdge::TopLeft, CursorStyle::ResizeUpLeftDownRight)
                        .top_0()
                        .left_0()
                        .w(corner_px)
                        .h(corner_px),
                )
                .child(
                    handle(ResizeEdge::TopRight, CursorStyle::ResizeUpRightDownLeft)
                        .top_0()
                        .right_0()
                        .w(corner_px)
                        .h(corner_px),
                )
                .child(
                    handle(ResizeEdge::BottomLeft, CursorStyle::ResizeUpRightDownLeft)
                        .bottom_0()
                        .left_0()
                        .w(corner_px)
                        .h(corner_px),
                )
                .child(
                    handle(ResizeEdge::BottomRight, CursorStyle::ResizeUpLeftDownRight)
                        .bottom_0()
                        .right_0()
                        .w(corner_px)
                        .h(corner_px),
                )
                .into_any_element(),
        )
    }
}
