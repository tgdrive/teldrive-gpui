//! Elevated glass-card Audio Viewer matching `AudioViewer` in `file-preview-dialog.tsx`,
//! driven by `MpvEngine` in audio-only mode (`vid=no`).

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, Styled, Window, div,
    prelude::FluentBuilder as _, px, relative,
};
use heroui_components::{ActiveHeroTheme as _, Button, HeroSize, Sizable as _};

use crate::TeldriveApp;
use crate::assets::{icon_svg, icons};
use crate::format::format_bytes;
use crate::preview::video_skin::format_media_time;

pub fn render_audio_viewer(
    app: &TeldriveApp,
    _window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let c = cx.hero_theme().colors;
    let entity = cx.entity().clone();
    let Some(preview) = app.preview.as_ref() else {
        return div().into_any_element();
    };
    let Some(item) = preview.current_item() else {
        return div().into_any_element();
    };
    let st = &preview.video;
    let snap = &st.snapshot;

    let accent_soft = gpui::hsla(c.accent.h, c.accent.s, c.accent.l, 0.16);
    let progress_pct = if snap.duration > 0.0 {
        (snap.time_pos / snap.duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let duration_for_seek = snap.duration;
    let size_text = item.size.map(format_bytes).unwrap_or_default();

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
                .w(px(520.0))
                .p(px(28.0))
                .rounded(px(22.0))
                .bg(c.surface)
                .border_1()
                .border_color(c.border)
                .flex()
                .flex_col()
                .items_center()
                .gap(px(18.0))
                .child(
                    div()
                        .size(px(88.0))
                        .rounded(px(22.0))
                        .bg(accent_soft)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon_svg(icons::FILE_AUDIO, 42.0, c.accent)),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            div()
                                .max_w_full()
                                .text_size(px(16.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c.foreground)
                                .truncate()
                                .child(item.name.clone()),
                        )
                        .when(!size_text.is_empty(), |d| {
                            d.child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(c.muted)
                                    .child(size_text),
                            )
                        }),
                )
                .when_some(st.error.clone(), |d, err| {
                    d.child(
                        div()
                            .w_full()
                            .p(px(10.0))
                            .rounded(px(10.0))
                            .bg(gpui::hsla(c.danger.h, c.danger.s, c.danger.l, 0.14))
                            .text_size(px(12.0))
                            .text_color(c.danger)
                            .child(err),
                    )
                })
                // Scrubber bar
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .id("audio-time-slider")
                                .w_full()
                                .h(px(16.0))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .on_mouse_down(MouseButton::Left, {
                                    let entity = entity.clone();
                                    move |ev: &MouseDownEvent, window, cx| {
                                        let vp_w = f32::from(window.viewport_size().width);
                                        let bar_left = (vp_w - 464.0) / 2.0;
                                        let ratio =
                                            ((f32::from(ev.position.x) - bar_left) / 464.0)
                                                .clamp(0.0, 1.0)
                                                as f64;
                                        if duration_for_seek > 0.0 {
                                            entity.update(cx, |this, cx| {
                                                if let Some(ref mut p) = this.preview
                                                    && let Some(ref engine) = p.video.engine
                                                {
                                                    engine.seek_absolute(duration_for_seek * ratio);
                                                    cx.notify();
                                                }
                                            });
                                        }
                                    }
                                })
                                .child(
                                    div()
                                        .relative()
                                        .w_full()
                                        .h(px(6.0))
                                        .rounded_full()
                                        .bg(c.surface_tertiary)
                                        .child(
                                            div()
                                                .absolute()
                                                .top_0()
                                                .bottom_0()
                                                .left_0()
                                                .w(relative(progress_pct))
                                                .rounded_full()
                                                .bg(c.accent),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_row()
                                .justify_between()
                                .text_size(px(11.5))
                                .text_color(c.muted)
                                .child(format_media_time(snap.time_pos))
                                .child(format_media_time(snap.duration)),
                        ),
                )
                // Transport controls
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            Button::new("audio-seek-back")
                                .label("-10s")
                                .ghost()
                                .with_size(HeroSize::Sm)
                                .on_click({
                                    let entity = entity.clone();
                                    move |_, _, cx| {
                                        entity.update(cx, |this, cx| {
                                            if let Some(ref mut p) = this.preview
                                                && let Some(ref engine) = p.video.engine
                                            {
                                                engine.seek_relative(-10.0);
                                                cx.notify();
                                            }
                                        });
                                    }
                                }),
                        )
                        .child(
                            Button::new("audio-play-pause")
                                .label(if snap.paused { "Play" } else { "Pause" })
                                .primary()
                                .on_click({
                                    let entity = entity.clone();
                                    move |_, _, cx| {
                                        entity.update(cx, |this, cx| {
                                            if let Some(ref mut p) = this.preview
                                                && let Some(ref engine) = p.video.engine
                                            {
                                                engine.toggle_pause();
                                                cx.notify();
                                            }
                                        });
                                    }
                                }),
                        )
                        .child(
                            Button::new("audio-seek-fwd")
                                .label("+10s")
                                .ghost()
                                .with_size(HeroSize::Sm)
                                .on_click({
                                    let entity = entity.clone();
                                    move |_, _, cx| {
                                        entity.update(cx, |this, cx| {
                                            if let Some(ref mut p) = this.preview
                                                && let Some(ref engine) = p.video.engine
                                            {
                                                engine.seek_relative(10.0);
                                                cx.notify();
                                            }
                                        });
                                    }
                                }),
                        )
                        .child(
                            Button::new("audio-speed")
                                .label(format!("{:.2}×", snap.speed))
                                .secondary()
                                .with_size(HeroSize::Sm)
                                .on_click({
                                    let entity = entity.clone();
                                    move |_, _, cx| {
                                        entity.update(cx, |this, cx| {
                                            if let Some(ref mut p) = this.preview {
                                                p.video.step_speed(1);
                                                cx.notify();
                                            }
                                        });
                                    }
                                }),
                        )
                        .child(
                            Button::new("audio-loop")
                                .label(if snap.looping { "Loop: On" } else { "Loop" })
                                .ghost()
                                .with_size(HeroSize::Sm)
                                .on_click({
                                    let entity = entity.clone();
                                    let next_loop = !snap.looping;
                                    move |_, _, cx| {
                                        entity.update(cx, |this, cx| {
                                            if let Some(ref mut p) = this.preview
                                                && let Some(ref engine) = p.video.engine
                                            {
                                                engine.set_loop(next_loop);
                                                cx.notify();
                                            }
                                        });
                                    }
                                }),
                        ),
                ),
        )
        .into_any_element()
}
