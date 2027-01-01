//! Native GPUI Image Viewer matching `teldrive/ui/src/components/file-preview-dialog.tsx`:
//! zoom 25%–500%, mouse-wheel zoom, click-drag pan when zoomed, 90° rotation,
//! and a floating translucent bottom glass pill toolbar.

use std::sync::Arc;

use gpui::{
    AnyElement, Context, ImageSource, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, ParentElement, RenderImage,
    ScrollDelta, ScrollEvent, StatefulInteractiveElement as _, Styled, StyledImage as _, Window,
    div, img,
    prelude::FluentBuilder as _, px,
};
use heroui_components::ActiveHeroTheme as _;
use image::{DynamicImage, Frame, RgbaImage};
use smallvec::smallvec;

use crate::TeldriveApp;
use crate::assets::{icon_svg, icons};

pub const MIN_ZOOM: f32 = 0.25;
pub const MAX_ZOOM: f32 = 5.0;
pub const ZOOM_STEP: f32 = 0.25;

#[derive(Default)]
pub struct ImageViewerState {
    pub decoded_base: Option<DynamicImage>,
    pub render_image: Option<Arc<RenderImage>>,
    pub natural_width: u32,
    pub natural_height: u32,
    pub zoom: f32,
    pub rotation_deg: u16,
    pub pan_x: f32,
    pub pan_y: f32,
    pub dragging: bool,
    pub drag_origin: (f32, f32),
    pub pan_origin: (f32, f32),
}

impl ImageViewerState {
    pub fn new() -> Self {
        Self {
            zoom: 1.0,
            ..Self::default()
        }
    }

    pub fn load_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        let dyn_img = image::load_from_memory(bytes)
            .map_err(|e| format!("Failed to decode image: {e}"))?;
        self.natural_width = dyn_img.width();
        self.natural_height = dyn_img.height();
        self.zoom = 1.0;
        self.rotation_deg = 0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.dragging = false;
        self.render_image = Some(dynamic_to_gpui_render_image(&dyn_img));
        self.decoded_base = Some(dyn_img);
        Ok(())
    }

    pub fn zoom_in(&mut self) {
        self.zoom = (self.zoom + ZOOM_STEP).min(MAX_ZOOM);
    }

    pub fn zoom_out(&mut self) {
        self.zoom = (self.zoom - ZOOM_STEP).max(MIN_ZOOM);
        if self.zoom <= 1.0 {
            self.pan_x = 0.0;
            self.pan_y = 0.0;
        }
    }

    pub fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
    }

    pub fn rotate_cw(&mut self) {
        self.rotation_deg = (self.rotation_deg + 90) % 360;
        self.rebuild_rotated();
    }

    fn rebuild_rotated(&mut self) {
        let Some(ref base) = self.decoded_base else {
            return;
        };
        let rotated = match self.rotation_deg {
            90 => base.rotate90(),
            180 => base.rotate180(),
            270 => base.rotate270(),
            _ => base.clone(),
        };
        self.natural_width = rotated.width();
        self.natural_height = rotated.height();
        self.render_image = Some(dynamic_to_gpui_render_image(&rotated));
    }
}

/// Convert an `image::DynamicImage` into a GPUI `RenderImage` (swapping RGBA -> BGRA).
pub fn dynamic_to_gpui_render_image(img: &DynamicImage) -> Arc<RenderImage> {
    let mut rgba: RgbaImage = img.to_rgba8();
    for pixel in rgba.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(smallvec![Frame::new(rgba)]))
}

pub fn render_image_viewer(
    app: &TeldriveApp,
    window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let c = cx.hero_theme().colors;
    let entity = cx.entity().clone();
    let Some(preview) = app.preview.as_ref() else {
        return div().into_any_element();
    };
    let st = &preview.image;

    let vp = window.viewport_size();
    let avail_w = (f32::from(vp.width) - 80.0).max(320.0);
    let avail_h = (f32::from(vp.height) - 160.0).max(240.0);

    let (disp_w, disp_h) = if st.natural_width > 0 && st.natural_height > 0 {
        let nw = st.natural_width as f32;
        let nh = st.natural_height as f32;
        let fit = (avail_w / nw).min(avail_h / nh).min(1.0);
        (nw * fit * st.zoom, nh * fit * st.zoom)
    } else {
        (avail_w * st.zoom, avail_h * st.zoom)
    };

    let zoom_pct = (st.zoom * 100.0).round() as u32;
    let dims_label = if st.natural_width > 0 && st.natural_height > 0 {
        format!("{} × {}", st.natural_width, st.natural_height)
    } else {
        String::new()
    };

    let pill_bg = gpui::hsla(0.0, 0.0, 0.08, 0.82);
    let pill_border = gpui::hsla(0.0, 0.0, 1.0, 0.14);
    let pill_hover = gpui::hsla(0.0, 0.0, 1.0, 0.12);
    let pill_fg = gpui::hsla(0.0, 0.0, 0.96, 1.0);
    let pill_muted = gpui::hsla(0.0, 0.0, 0.72, 1.0);

    let canvas = div()
        .id("preview-image-stage")
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .when(st.zoom > 1.0, |d| d.cursor_grab())
        .on_scroll({
            let entity = entity.clone();
            move |ev: &ScrollEvent, _, cx| {
                let dy = match ev.delta {
                    ScrollDelta::Lines(pt) => pt.y,
                    ScrollDelta::Pixels(pt) => f32::from(pt.y) / 36.0,
                };
                if dy.abs() > 0.01 {
                    entity.update(cx, |this, cx| {
                        if let Some(ref mut p) = this.preview {
                            if dy > 0.0 {
                                p.image.zoom_in();
                            } else {
                                p.image.zoom_out();
                            }
                            cx.notify();
                        }
                    });
                }
            }
        })
        .on_mouse_down(MouseButton::Left, {
            let entity = entity.clone();
            move |ev: &MouseDownEvent, _, cx| {
                entity.update(cx, |this, cx| {
                    if let Some(ref mut p) = this.preview
                        && p.image.zoom > 1.0
                    {
                        p.image.dragging = true;
                        p.image.drag_origin = (f32::from(ev.position.x), f32::from(ev.position.y));
                        p.image.pan_origin = (p.image.pan_x, p.image.pan_y);
                        cx.notify();
                    }
                });
            }
        })
        .on_mouse_move({
            let entity = entity.clone();
            move |ev: &MouseMoveEvent, _, cx| {
                entity.update(cx, |this, cx| {
                    if let Some(ref mut p) = this.preview
                        && p.image.dragging
                    {
                        let dx = f32::from(ev.position.x) - p.image.drag_origin.0;
                        let dy = f32::from(ev.position.y) - p.image.drag_origin.1;
                        p.image.pan_x = p.image.pan_origin.0 + dx;
                        p.image.pan_y = p.image.pan_origin.1 + dy;
                        cx.notify();
                    }
                });
            }
        })
        .on_mouse_up(MouseButton::Left, {
            let entity = entity.clone();
            move |_: &MouseUpEvent, _, cx| {
                entity.update(cx, |this, _| {
                    if let Some(ref mut p) = this.preview {
                        p.image.dragging = false;
                    }
                });
            }
        })
        .when_some(st.render_image.clone(), |stage, rimg| {
            stage.child(
                div()
                    .relative()
                    .left(px(st.pan_x))
                    .top(px(st.pan_y))
                    .child(
                        img(ImageSource::Render(rimg))
                            .w(px(disp_w))
                            .h(px(disp_h))
                            .object_fit(ObjectFit::Contain)
                            .rounded(px(6.0)),
                    ),
            )
        })
        .when(st.render_image.is_none(), |stage| {
            stage.child(
                div()
                    .text_size(px(13.0))
                    .text_color(c.muted)
                    .child("Decoding image…"),
            )
        })
        // Bottom floating glass pill toolbar
        .child(
            div()
                .absolute()
                .bottom(px(20.0))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .h(px(40.0))
                        .px(px(10.0))
                        .rounded_full()
                        .bg(pill_bg)
                        .border_1()
                        .border_color(pill_border)
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(pill_icon_btn(
                            "img-zoom-out",
                            icons::MAGNIFIER_MINUS,
                            pill_fg,
                            pill_hover,
                            {
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        if let Some(ref mut p) = this.preview {
                                            p.image.zoom_out();
                                            cx.notify();
                                        }
                                    });
                                }
                            },
                        ))
                        .child(
                            div()
                                .id("img-zoom-reset")
                                .px(px(8.0))
                                .h(px(28.0))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(12.0))
                                .text_color(pill_fg)
                                .cursor_pointer()
                                .hover(move |s| s.bg(pill_hover))
                                .on_click({
                                    let entity = entity.clone();
                                    move |_, _, cx| {
                                        entity.update(cx, |this, cx| {
                                            if let Some(ref mut p) = this.preview {
                                                p.image.reset_view();
                                                cx.notify();
                                            }
                                        });
                                    }
                                })
                                .child(format!("{zoom_pct}%")),
                        )
                        .child(pill_icon_btn(
                            "img-zoom-in",
                            icons::MAGNIFIER_PLUS,
                            pill_fg,
                            pill_hover,
                            {
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        if let Some(ref mut p) = this.preview {
                                            p.image.zoom_in();
                                            cx.notify();
                                        }
                                    });
                                }
                            },
                        ))
                        .child(div().w(px(1.0)).h(px(18.0)).mx(px(4.0)).bg(pill_border))
                        .child(pill_icon_btn(
                            "img-rotate-cw",
                            icons::ARROW_ROTATE_RIGHT,
                            pill_fg,
                            pill_hover,
                            {
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        if let Some(ref mut p) = this.preview {
                                            p.image.rotate_cw();
                                            cx.notify();
                                        }
                                    });
                                }
                            },
                        ))
                        .when(!dims_label.is_empty(), |bar| {
                            bar.child(div().w(px(1.0)).h(px(18.0)).mx(px(4.0)).bg(pill_border))
                                .child(
                                    div()
                                        .px(px(8.0))
                                        .text_size(px(11.0))
                                        .text_color(pill_muted)
                                        .child(dims_label),
                                )
                        }),
                ),
        );

    canvas.into_any_element()
}

fn pill_icon_btn(
    id: &'static str,
    icon: &'static str,
    fg: gpui::Hsla,
    hover: gpui::Hsla,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .size(px(28.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .on_click(on_click)
        .child(icon_svg(icon, 14.0, fg))
}
