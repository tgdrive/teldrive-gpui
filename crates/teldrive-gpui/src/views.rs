//! HeroUI-GPUI views for every Teldrive route.

use gpui::{
    AnyElement, Bounds, Context, InteractiveElement as _, IntoElement, ParentElement, PathBuilder,
    Pixels, SharedString, StatefulInteractiveElement as _, Styled, StyledImage as _, Window, canvas, div, point,
    prelude::FluentBuilder as _, px,
};
use gpui_base::{Scrollbar, ScrollbarMode};
use heroui_components::{
    ActiveHeroTheme as _, Alert, Button, Card, CardDescription, CardHeader,
    CardTitle, Checkbox, Chip, Disableable as _, EmptyState, HeroColor, HeroSize, Input,
    Anchor, Popover, ProgressBar, Select, Selectable as _, Sizable as _, Spinner, Tab, Tabs,
};
use teldrive_api::types::{
    FileCategory, FileEntry, FileKind, FileSort, SharePermission, SortOrder,
};
use uuid::Uuid;

use crate::{
    ActiveModal, LoginMethod, LoginStep, TeldriveApp,
    assets::{file_type_icon, icon_svg, icons},
    format::{category_label, format_bytes, format_date},
    parent_path, queries,
    router::{
        FileViewMode, FilesSearch, SearchParams, SettingsTab, SharedBrowseParams, TeldriveRoute,
    },
    theme,
};

pub fn render_active_route(
    app: &mut TeldriveApp,
    window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let route = app.router.read(cx).current().clone();
    match route {
        TeldriveRoute::Login => render_login(app, window, cx),
        TeldriveRoute::Files(search) => render_files(app, search, window, cx),
        TeldriveRoute::Search(params) => render_search(app, params, window, cx),
        TeldriveRoute::Shared(params) => render_shared_browser(app, params, false, window, cx),
        TeldriveRoute::SharedWithMe(params) => {
            render_shared_browser(app, params, true, window, cx)
        }
        TeldriveRoute::Trash => render_trash(app, cx),
        TeldriveRoute::Storage => render_storage(app, window, cx),
        TeldriveRoute::Tasks(search) => crate::tasks_view::render_tasks(app, search, cx),
        TeldriveRoute::TaskDetail { job_id } => {
            crate::tasks_view::render_task_detail(app, job_id, cx)
        }
        TeldriveRoute::Settings(tab) => crate::settings_view::render_settings(app, tab, window, cx),
    }
}

fn page_header(
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    actions: Vec<AnyElement>,
    cx: &Context<TeldriveApp>,
) -> AnyElement {
    let c = cx.hero_theme().colors;
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .pb(px(16.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(22.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(c.foreground)
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(c.muted)
                        .child(subtitle.into()),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .children(actions),
        )
        .into_any_element()
}

fn render_login(
    app: &mut TeldriveApp,
    window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let hero_theme = cx.hero_theme();
    let c = hero_theme.colors;
    let sidebar_bg = theme::sidebar_bg(hero_theme.mode);
    let method = app.login_method;
    let entity = cx.entity();

    if app.auth_checking {
        return div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.0))
            .bg(c.background)
            .text_color(c.foreground)
            .child(Spinner::new().lg())
            .child(
                div()
                    .text_size(px(14.0))
                    .text_color(c.muted)
                    .child("Restoring session…"),
            )
            .into_any_element();
    }

    let method_body = match method {
        LoginMethod::Phone => {
            let (field_label, field_hint, btn_label) = match app.login_step {
                LoginStep::Phone => (
                    "Phone number",
                    "Include your country code (E.164). Telegram will send a login code.",
                    "Send code",
                ),
                LoginStep::Code => (
                    "Verification code",
                    "Enter the 5-digit code sent to your Telegram app.",
                    "Verify code",
                ),
                LoginStep::Password => (
                    "Two-factor password",
                    "Your Telegram account has 2FA enabled.",
                    "Sign in",
                ),
            };
            let active_input = match app.login_step {
                LoginStep::Phone => Input::new(&app.login_phone_input)
                    .secondary()
                    .prefix(icon_svg(icons::PERSON, 15.0, c.muted)),
                LoginStep::Code => Input::new(&app.login_code_input)
                    .secondary()
                    .prefix(icon_svg(icons::SHIELD_CHECK, 15.0, c.muted)),
                LoginStep::Password => Input::new(&app.login_password_input)
                    .secondary()
                    .prefix(icon_svg(icons::LOCK, 15.0, c.muted)),
            };
            let step = app.login_step;
            let pending = app.login_pending;
            div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(c.foreground)
                                .child(field_label),
                        )
                        .child(active_input)
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(c.muted)
                                .child(field_hint),
                        ),
                )
                .when_some(app.login_error.clone(), |d, err| {
                    d.child(Alert::new().danger().title("Sign in failed").description(err))
                })
                .child(
                    Button::new("btn-phone-login")
                        .label(if pending { "Please wait…" } else { btn_label })
                        .primary()
                        .full_width(true)
                        .disabled(pending)
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| match this.login_step {
                                    LoginStep::Phone => this.start_phone_login(cx),
                                    LoginStep::Code => this.verify_phone_code(cx),
                                    LoginStep::Password => this.verify_phone_password(cx),
                                });
                            }
                        }),
                )
                .when(step != LoginStep::Phone, |d| {
                    d.child(
                        Button::new("btn-phone-reset")
                            .label("Start again")
                            .secondary()
                            .full_width(true)
                            .disabled(pending)
                            .on_click({
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        this.reset_login_flow(cx);
                                    });
                                }
                            }),
                    )
                })
                .into_any_element()
        }
        LoginMethod::Qr => {
            let pending = app.login_pending;
            let qr_url = app.qr_url.clone();
            let qr_rows: [&str; 15] = [
                "111111101011111",
                "100000100110001",
                "101110101010101",
                "101110100010101",
                "101110101110101",
                "100000100110001",
                "111111101011111",
                "000000001100000",
                "101101110110101",
                "010010011001010",
                "111111101011011",
                "100000100100100",
                "101110101110111",
                "100000100010010",
                "111111101101101",
            ];
            let mut qr_grid = div().flex().flex_col().gap(px(0.0));
            for row_bits in qr_rows {
                let mut r = div().flex().flex_row().gap(px(0.0));
                for b in row_bits.bytes() {
                    r = r.child(div().size(px(10.0)).bg(if b == b'1' {
                        gpui::rgb(0x111111)
                    } else {
                        gpui::rgb(0xffffff)
                    }));
                }
                qr_grid = qr_grid.child(r);
            }
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.0))
                .when_some(app.login_error.clone(), |d, err| {
                    d.child(
                        div()
                            .w_full()
                            .child(Alert::new().danger().title("QR sign in failed").description(err)),
                    )
                })
                .child(if pending && qr_url.is_none() {
                    div()
                        .size(px(178.0))
                        .rounded(px(14.0))
                        .bg(c.surface_secondary)
                        .border_1()
                        .border_color(c.border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Spinner::new().lg())
                        .into_any_element()
                } else {
                    div()
                        .p(px(14.0))
                        .rounded(px(14.0))
                        .bg(gpui::rgb(0xffffff))
                        .border_1()
                        .border_color(c.border)
                        .child(qr_grid)
                        .into_any_element()
                })
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .text_size(px(14.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(c.foreground)
                        .child(icon_svg(icons::QR_CODE, 15.0, c.accent))
                        .child(if qr_url.is_some() {
                            "Waiting for Telegram scan…"
                        } else {
                            "Scan with Telegram"
                        }),
                )
                .when_some(qr_url.clone(), |d, url| {
                    let url_copy = url.clone();
                    d.child(
                        div()
                            .w_full()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(8.0))
                            .bg(c.surface_secondary)
                            .border_1()
                            .border_color(c.border)
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(11.0))
                                    .text_color(c.muted)
                                    .child(url),
                            )
                            .child(
                                Button::new("btn-copy-qr-url")
                                    .label("Copy link")
                                    .secondary()
                                    .with_size(HeroSize::Sm)
                                    .on_click({
                                        let entity = entity.clone();
                                        move |_, _, cx| {
                                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                                url_copy.clone(),
                                            ));
                                            entity.update(cx, |this, cx| {
                                                this.set_toast("Copied tg:// login URL", cx);
                                            });
                                        }
                                    }),
                            ),
                    )
                })
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(c.muted)
                        .child("Open Telegram → Settings → Devices → Link Desktop Device"),
                )
                .child(
                    Button::new("btn-qr-refresh")
                        .label(if qr_url.is_some() {
                            "Refresh QR code"
                        } else {
                            "Generate QR code"
                        })
                        .secondary()
                        .full_width(true)
                        .disabled(pending)
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    this.start_qr_login(cx);
                                });
                            }
                        }),
                )
                .into_any_element()
        }
        LoginMethod::Cookie => {
            let pending = app.login_pending;
            div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(c.foreground)
                                .child("Session Cookies"),
                        )
                        .child(
                            Input::new(&app.cookie_input)
                                .secondary()
                                .prefix(icon_svg(icons::LOCK, 15.0, c.muted)),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(c.muted)
                                .child("Paste a browser Cookie header (teldrive_access / teldrive_refresh) or JSON export. Saved locally with automatic refresh."),
                        ),
                )
                .when_some(app.login_error.clone(), |d, err| {
                    d.child(Alert::new().danger().title("Cookie import failed").description(err))
                })
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.0))
                        .child(
                            Button::new("btn-cookie-paste")
                                .label("Paste")
                                .secondary()
                                .disabled(pending)
                                .on_click({
                                    let entity = entity.clone();
                                    move |_, window, cx| {
                                        if let Some(item) = cx.read_from_clipboard() {
                                            if let Some(text) = item.text() {
                                                entity.update(cx, |this, cx| {
                                                    this.cookie_input.update(cx, |input, cx| {
                                                        input.set_value(text, window, cx);
                                                    });
                                                    cx.notify();
                                                });
                                            }
                                        }
                                    }
                                }),
                        )
                        .child(
                            div().flex_1().child(
                                Button::new("btn-cookie-login")
                                    .label(if pending {
                                        "Verifying cookies…"
                                    } else {
                                        "Sign in with Cookie"
                                    })
                                    .primary()
                                    .full_width(true)
                                    .disabled(pending)
                                    .on_click({
                                        let entity = entity.clone();
                                        move |_, _, cx| {
                                            entity.update(cx, |this, cx| {
                                                this.import_cookie_login(cx);
                                            });
                                        }
                                    }),
                            ),
                        ),
                )
                .into_any_element()
        }
    };

    let vw: f32 = window.viewport_size().width.into();
    let show_hero = vw >= 960.0;

    div()
        .size_full()
        .flex()
        .flex_row()
        .bg(c.background)
        .text_color(c.foreground)
        .when(show_hero, |root| {
            root.child(
                // Left hero panel matching `teldrive/ui/src/routes/login.tsx`
                div()
                    .flex_1()
                    .h_full()
                    .bg(sidebar_bg)
                    .border_r_1()
                    .border_color(c.border)
                    .p(px(48.0))
                    .flex()
                    .flex_col()
                    .justify_between()
                    .child(
                        div()
                            .size(px(44.0))
                            .rounded(px(12.0))
                            .bg(c.accent)
                            .text_color(c.accent_foreground)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(15.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("TD"),
                    )
                    .child(
                        div()
                            .max_w(px(520.0))
                            .flex()
                            .flex_col()
                            .gap(px(14.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(c.accent)
                                    .child("TELEGRAM CLOUD STORAGE"),
                            )
                            .child(
                                div()
                                    .text_size(px(36.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(c.foreground)
                                    .child("Your Telegram files, organized and ready to stream."),
                            )
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .text_color(c.muted)
                                    .child("Sign in with your Telegram account or import a browser session cookie to connect to your Teldrive server."),
                            ),
                    )
                    .child(div().h(px(24.0))),
            )
        })
        .child(
            // Right login card section matching `teldrive/ui/src/routes/login.tsx` + Desktop Server URL/API Key
            div()
                .when(show_hero, |d| d.w(px(540.0)))
                .when(!show_hero, |d| d.flex_1().px(px(16.0)))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .p(px(32.0))
                .child(
                    Card::new()
                        .w(px(440.0))
                        .p(px(24.0))
                        .gap(px(16.0))
                        .child(
                            CardHeader::new()
                                .child(CardTitle::new("Sign in to Teldrive"))
                                .child(CardDescription::new(
                                    "Connect via Telegram phone, QR code, or imported session cookies.",
                                )),
                        )
                        .child(
                            // Desktop Server URL field (shared across Phone, QR, and API Key login)
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(c.foreground)
                                        .child("Server URL"),
                                )
                                .child(
                                    Input::new(&app.server_url_input)
                                        .secondary()
                                        .prefix(icon_svg(icons::LINK, 15.0, c.muted)),
                                ),
                        )
                        .child(
                            Tabs::new("login-tabs")
                                .primary()
                                .child(
                                    Tab::new("login-tab-phone", "Phone")
                                        .selected(method == LoginMethod::Phone)
                                        .on_click({
                                            let entity = entity.clone();
                                            move |_, _, cx| {
                                                entity.update(cx, |this, cx| {
                                                    this.login_method = LoginMethod::Phone;
                                                    cx.notify();
                                                });
                                            }
                                        }),
                                )
                                .child(
                                    Tab::new("login-tab-qr", "QR Code")
                                        .selected(method == LoginMethod::Qr)
                                        .on_click({
                                            let entity = entity.clone();
                                            move |_, _, cx| {
                                                entity.update(cx, |this, cx| {
                                                    this.login_method = LoginMethod::Qr;
                                                    if this.qr_url.is_none() && !this.login_pending {
                                                        this.start_qr_login(cx);
                                                    } else {
                                                        cx.notify();
                                                    }
                                                });
                                            }
                                        }),
                                )
                                .child(
                                    Tab::new("login-tab-cookie", "Import Cookie")
                                        .selected(method == LoginMethod::Cookie)
                                        .on_click({
                                            let entity = entity.clone();
                                            move |_, _, cx| {
                                                entity.update(cx, |this, cx| {
                                                    this.login_method = LoginMethod::Cookie;
                                                    this.login_error = None;
                                                    cx.notify();
                                                });
                                            }
                                        }),
                                ),
                        )
                        .child(method_body),
                ),
        )
        .into_any_element()
}

fn render_files(
    app: &mut TeldriveApp,
    search: FilesSearch,
    window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let vw: f32 = window.viewport_size().width.into();
    let api = app.api.clone();
    let prev_files = match app.router.read(cx).previous_route() {
        Some(TeldriveRoute::Files(prev)) => Some(prev.clone()),
        _ => None,
    };
    let snap = app.query_client.update(cx, |qc, cx| {
        queries::ensure_files_with_previous(qc, api, &search, prev_files.as_ref(), cx)
    });
    let raw_initial_loading = snap.data.is_none() && snap.error.is_none();
    app.router
        .update(cx, |r, cx| r.sync_loading(raw_initial_loading, cx));
    let show_pending = app.router.read(cx).is_pending_visible();

    let mut content = div()
        .flex_1()
        .h_full()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(12.0));

    if let Some(err) = &snap.error {
        if snap.data.is_none() {
            content = content.child(
                Alert::new()
                    .danger()
                    .title("Unable to load files")
                    .description(err.message.clone()),
            );
        }
    }

    let is_loading = raw_initial_loading && show_pending;
    let items: Vec<FileEntry> = snap
        .data
        .as_ref()
        .map(|d| d.items.clone())
        .unwrap_or_default();

    let next_cursor: Option<String> = snap
        .data
        .as_ref()
        .and_then(|d| d.next_cursor.as_ref())
        .map(|c| c.to_string());
    let pane_vw = if search.split { vw * 0.5 } else { vw };
    let primary_pane = render_file_browser_card(
        app,
        &items,
        next_cursor,
        &search,
        "primary",
        is_loading,
        pane_vw,
        cx,
    );

    if search.split {
        let mut secondary_search = search.clone();
        secondary_search.path = app.split_secondary_path.clone();
        secondary_search.parent_id = search.secondary_parent_id;
        let api2 = app.api.clone();
        let sec_snap = app
            .query_client
            .update(cx, |qc, cx| queries::ensure_files(qc, api2, &secondary_search, cx));
        let sec_loading = sec_snap.data.is_none() && sec_snap.error.is_none();
        let sec_items: Vec<FileEntry> = sec_snap
            .data
            .as_ref()
            .map(|d| d.items.clone())
            .unwrap_or_default();
        let sec_next_cursor: Option<String> = sec_snap
            .data
            .as_ref()
            .and_then(|d| d.next_cursor.as_ref())
            .map(|c| c.to_string());
        let secondary_pane = render_file_browser_card(
            app,
            &sec_items,
            sec_next_cursor,
            &secondary_search,
            "secondary",
            sec_loading,
            pane_vw,
            cx,
        );
        content = content.child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_row()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .child(primary_pane),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .child(secondary_pane),
                ),
        );
    } else {
        content = content.child(primary_pane);
    }

    content.into_any_element()
}

/// Inline centered empty state matching `teldrive/ui/src/features/files/file-browser.tsx`.
fn render_file_browser_empty_state(
    title: impl Into<SharedString>,
    hint: impl Into<SharedString>,
    cx: &Context<TeldriveApp>,
) -> AnyElement {
    let c = cx.hero_theme().colors;
    let badge_bg = theme::default_hover_tint(c.default);
    div()
        .flex_1()
        .w_full()
        .h_full()
        .min_h(px(320.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .px(px(24.0))
        .child(
            div()
                .mb(px(12.0))
                .size(px(44.0))
                .rounded(px(12.0))
                .bg(badge_bg)
                .flex()
                .items_center()
                .justify_center()
                .child(icon_svg(icons::FOLDER, 20.0, c.muted)),
        )
        .child(
            div()
                .text_size(px(14.0))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(c.foreground)
                .child(title.into()),
        )
        .child(
            div()
                .mt(px(4.0))
                .text_size(px(12.0))
                .text_color(c.muted)
                .child(hint.into()),
        )
        .into_any_element()
}

fn render_file_browser_card(
    app: &TeldriveApp,
    items: &[FileEntry],
    next_cursor: Option<String>,
    search: &FilesSearch,
    pane_id: &str,
    is_loading: bool,
    vw: f32,
    cx: &Context<TeldriveApp>,
) -> AnyElement {
    let hero_theme = cx.hero_theme();
    let c = hero_theme.colors;
    let accent_soft_bg = theme::accent_tint_10(c.accent);
    let hover_bg = theme::default_hover_tint(c.default);
    let entity = cx.entity();
    let is_primary = pane_id == "primary";
    let show_create_upload = !search.recent && !search.bookmarked;
    let show_size_col = vw >= 640.0;
    let show_mod_col = vw >= 1024.0;

    let root_label = if search.recent {
        "Recent"
    } else if search.bookmarked {
        "Bookmarks"
    } else {
        "My Files"
    };

    let sort_label = match search.sort {
        FileSort::Name => "Name",
        FileSort::UpdatedAt => "Modified",
        FileSort::Size => "Size",
        FileSort::Id => "ID",
    };

    // Build clickable multi-segment breadcrumbs (`My Files / Movies / 2026`)
    let mut crumbs = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .px(px(6.0))
        .text_size(px(14.0))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(c.foreground)
        .child(
            div()
                .id(SharedString::from(format!("crumb-root-{pane_id}")))
                .px(px(6.0))
                .py(px(3.0))
                .rounded(px(6.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click({
                    let entity = entity.clone();
                    let mut next = search.clone();
                    next.path = "/".to_string();
                    next.parent_id = None;
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            if is_primary {
                                this.navigate(TeldriveRoute::Files(next.clone()), false, cx);
                            } else {
                                this.split_secondary_path = "/".to_string();
                                let mut route_next = match this.router.read(cx).current().clone() {
                                    TeldriveRoute::Files(f) => f,
                                    _ => next.clone(),
                                };
                                route_next.secondary_parent_id = None;
                                this.navigate(TeldriveRoute::Files(route_next), true, cx);
                            }
                        });
                    }
                })
                .child(icon_svg(icons::FOLDER, 15.0, c.muted))
                .child(root_label),
        );

    let segments: Vec<&str> = search
        .path
        .trim_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    let mut accum = String::new();
    for (seg_idx, seg) in segments.iter().enumerate() {
        accum.push('/');
        accum.push_str(seg);
        let target_path = accum.clone();
        crumbs = crumbs
            .child(icon_svg(icons::CHEVRON_RIGHT, 12.0, c.muted))
            .child(
                div()
                    .id(SharedString::from(format!("crumb-{pane_id}-{seg_idx}")))
                    .px(px(6.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .on_click({
                        let entity = entity.clone();
                        let mut next = search.clone();
                        next.path = target_path.clone();
                        next.parent_id = None;
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if is_primary {
                                    this.navigate(TeldriveRoute::Files(next.clone()), false, cx);
                                } else {
                                    this.split_secondary_path = target_path.clone();
                                    let mut route_next = match this.router.read(cx).current().clone() {
                                        TeldriveRoute::Files(f) => f,
                                        _ => next.clone(),
                                    };
                                    route_next.secondary_parent_id = None;
                                    this.navigate(TeldriveRoute::Files(route_next), true, cx);
                                }
                            });
                        }
                    })
                    .child((*seg).to_string()),
            );
    }

    let sort_popover_id = SharedString::from(format!("sort-popover-{pane_id}"));
    let upload_popover_id = SharedString::from(format!("upload-popover-{pane_id}"));
    let sort_btn_id = SharedString::from(format!("btn-sort-{pane_id}"));
    let upload_btn_id = SharedString::from(format!("btn-upload-{pane_id}"));

    let secondary_icon_btn = |id: String,
                              icon_path: &'static str,
                              on_click: Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App)>| {
        div()
            .id(SharedString::from(id))
            .size(px(32.0))
            .rounded_full()
            .bg(c.default)
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| s.opacity(0.88))
            .on_click(move |ev, w, cx| on_click(ev, w, cx))
            .child(icon_svg(icon_path, 15.0, c.foreground))
    };

    let toggle_icon_btn = |id: String,
                           icon_path: &'static str,
                           active: bool,
                           on_click: Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App)>| {
        let fg = if active { c.foreground } else { c.muted };
        div()
            .id(SharedString::from(id))
            .size(px(32.0))
            .rounded_full()
            .when(active, |d| d.bg(c.default))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| if active { s.opacity(0.88) } else { s.bg(hover_bg) })
            .on_click(move |ev, w, cx| on_click(ev, w, cx))
            .child(icon_svg(icon_path, 15.0, fg))
    };

    // Exact `FileBrowser` Card.Header toolbar from `file-browser.tsx` + `file-sort-controls.tsx`
    let toolbar = div()
        .relative()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .px(px(16.0))
        .py(px(12.0))
        .border_b_1()
        .border_color(c.border)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .min_w_0()
                .child(
                    div()
                        .id(SharedString::from(format!("fb-back-{pane_id}")))
                        .size(px(32.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    this.router.update(cx, |r, cx| r.back(cx));
                                });
                            }
                        })
                        .child(icon_svg(icons::ARROW_LEFT, 15.0, c.muted)),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("fb-up-{pane_id}")))
                        .size(px(32.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .on_click({
                            let entity = entity.clone();
                            let mut next = search.clone();
                            next.path = parent_path(&search.path);
                            next.parent_id = None;
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    if is_primary {
                                        this.navigate(TeldriveRoute::Files(next.clone()), false, cx);
                                    } else {
                                        this.split_secondary_path =
                                            parent_path(&this.split_secondary_path);
                                        let mut route_next =
                                            match this.router.read(cx).current().clone() {
                                                TeldriveRoute::Files(f) => f,
                                                _ => next.clone(),
                                            };
                                        route_next.secondary_parent_id = None;
                                        this.navigate(TeldriveRoute::Files(route_next), true, cx);
                                    }
                                });
                            }
                        })
                        .child(icon_svg(icons::ARROW_UP, 15.0, c.muted)),
                )
                .child(crumbs),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    Popover::new(sort_popover_id)
                        .anchor(Anchor::TopRight)
                        .when(is_primary, |p| {
                            p.open(app.sort_menu_open).on_open_change({
                                let entity = entity.clone();
                                move |open, _, cx| {
                                    let open = *open;
                                    entity.update(cx, |this, cx| {
                                        this.sort_menu_open = open;
                                        if open {
                                            this.upload_menu_open = false;
                                        }
                                        cx.notify();
                                    });
                                }
                            })
                        })
                        .w(px(140.0))
                        .p(px(4.0))
                        .gap(px(2.0))
                        .trigger_with(move |_is_open, _, _| {
                            div()
                                .id(sort_btn_id.clone())
                                .h(px(32.0))
                                .px(px(12.0))
                                .rounded_full()
                                .bg(c.default)
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .text_size(px(13.0))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(c.foreground)
                                .cursor_pointer()
                                .hover(move |s| s.opacity(0.88))
                                .child(sort_label)
                                .child(icon_svg(icons::CHEVRON_DOWN, 12.0, c.muted))
                                .into_any_element()
                        })
                        .content({
                            let entity = entity.clone();
                            let search = search.clone();
                            move |_, _, cx| {
                                let pop = cx.entity();
                                let sort_options = [
                                    ("Name", FileSort::Name),
                                    ("Modified", FileSort::UpdatedAt),
                                    ("Size", FileSort::Size),
                                ];
                                let mut list = div().flex().flex_col().gap(px(2.0));
                                for (label, sort_val) in sort_options {
                                    let active = search.sort == sort_val;
                                    list = list.child(
                                        div()
                                            .id(SharedString::from(format!("sort-opt-{label}")))
                                            .h(px(32.0))
                                            .px(px(10.0))
                                            .rounded(px(8.0))
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .text_size(px(13.0))
                                            .text_color(if active { c.accent } else { c.foreground })
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(hover_bg))
                                            .on_click({
                                                let entity = entity.clone();
                                                let pop = pop.clone();
                                                let mut next = search.clone();
                                                next.sort = sort_val;
                                                move |_, window, cx| {
                                                    pop.update(cx, |s, cx| s.dismiss(window, cx));
                                                    entity.update(cx, |this, cx| {
                                                        this.sort_menu_open = false;
                                                        this.navigate(
                                                            TeldriveRoute::Files(next.clone()),
                                                            true,
                                                            cx,
                                                        );
                                                    });
                                                }
                                            })
                                            .child(label)
                                            .when(active, |d| {
                                                d.child(icon_svg(icons::CHECK, 13.0, c.accent))
                                            }),
                                    );
                                }
                                list
                            }
                        })
                )
                .child(secondary_icon_btn(
                    format!("btn-order-{pane_id}"),
                    if search.order == SortOrder::Asc {
                        icons::ARROW_UP
                    } else {
                        icons::ARROW_DOWN
                    },
                    Box::new({
                        let entity = entity.clone();
                        let mut next = search.clone();
                        next.order = if next.order == SortOrder::Asc {
                            SortOrder::Desc
                        } else {
                            SortOrder::Asc
                        };
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                this.navigate(TeldriveRoute::Files(next.clone()), true, cx);
                            });
                        }
                    }),
                ))
                .child(secondary_icon_btn(
                    format!("btn-split-{pane_id}"),
                    icons::LAYOUT_SPLIT_COLUMNS,
                    Box::new({
                        let entity = entity.clone();
                        let mut next = search.clone();
                        next.split = !next.split;
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                this.navigate(TeldriveRoute::Files(next.clone()), true, cx);
                            });
                        }
                    }),
                ))
                .when(show_create_upload, |bar| {
                    bar.child(secondary_icon_btn(
                        format!("btn-new-folder-{pane_id}"),
                        icons::PLUS,
                        Box::new({
                            let entity = entity.clone();
                            move |_, window, cx| {
                                entity.update(cx, |this, cx| {
                                    this.open_create_folder_modal(window, cx);
                                });
                            }
                        }),
                    ))
                    .child(
                        Popover::new(upload_popover_id)
                            .anchor(Anchor::TopRight)
                            .when(is_primary, |p| {
                                p.open(app.upload_menu_open).on_open_change({
                                    let entity = entity.clone();
                                    move |open, _, cx| {
                                        let open = *open;
                                        entity.update(cx, |this, cx| {
                                            this.upload_menu_open = open;
                                            if open {
                                                this.sort_menu_open = false;
                                            }
                                            cx.notify();
                                        });
                                    }
                                })
                            })
                            .w(px(184.0))
                            .p(px(4.0))
                            .gap(px(2.0))
                            .trigger_with(move |_is_open, _, _| {
                                div()
                                    .id(upload_btn_id.clone())
                                    .size(px(32.0))
                                    .rounded_full()
                                    .bg(c.accent)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.9))
                                    .child(icon_svg(
                                        icons::ARROW_UP_FROM_LINE,
                                        15.0,
                                        c.accent_foreground,
                                    ))
                                    .into_any_element()
                            })
                            .content({
                                let entity = entity.clone();
                                let parent_id = search.parent_id;
                                let current_path = search.path.clone();
                                move |_, _, cx| {
                                    let pop = cx.entity();
                                    let entries = [
                                        ("upload-files", icons::ARROW_UP_FROM_LINE, "Upload files"),
                                        ("upload-folder", icons::FOLDER, "Upload folder"),
                                        ("upload-bg", icons::LAYERS, "Background upload"),
                                    ];
                                    let mut list = div().flex().flex_col().gap(px(2.0));
                                    for (id, icon_path, label) in entries {
                                        list = list.child(
                                            div()
                                                .id(id)
                                                .h(px(34.0))
                                                .px(px(10.0))
                                                .rounded(px(8.0))
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(8.0))
                                                .text_size(px(13.0))
                                                .text_color(c.foreground)
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(hover_bg))
                                                .on_click({
                                                    let entity = entity.clone();
                                                    let pop = pop.clone();
                                                    let current_path = current_path.clone();
                                                    move |_, window, cx| {
                                                        pop.update(cx, |s, cx| {
                                                            s.dismiss(window, cx)
                                                        });
                                                        if id == "upload-bg" {
                                                            let dest = current_path.clone();
                                                            entity.update(cx, |this, cx| {
                                                                this.upload_menu_open = false;
                                                                this.open_background_upload_modal(
                                                                    dest, window, cx,
                                                                );
                                                            });
                                                            return;
                                                        }
                                                        let is_folder = id == "upload-folder";
                                                        let prompt = cx.prompt_for_paths(
                                                            gpui::PathPromptOptions {
                                                                files: !is_folder,
                                                                directories: is_folder,
                                                                multiple: true,
                                                                prompt: Some(label.into()),
                                                            },
                                                        );
                                                        entity.update(cx, |this, cx| {
                                                            this.upload_menu_open = false;
                                                            cx.notify();
                                                            cx.spawn(async move |this, cx| {
                                                                if let Ok(Ok(Some(paths))) =
                                                                    prompt.await
                                                                {
                                                                    let _ = this.update(
                                                                        cx,
                                                                        |app, cx| {
                                                                            crate::transfers::start_upload_paths(
                                                                                app,
                                                                                paths,
                                                                                parent_id,
                                                                                cx,
                                                                            );
                                                                        },
                                                                    );
                                                                }
                                                            })
                                                            .detach();
                                                        });
                                                    }
                                                })
                                                .child(icon_svg(icon_path, 14.0, c.muted))
                                                .child(label),
                                        );
                                    }
                                    list
                                }
                            })
                    )
                })
                .child(toggle_icon_btn(
                    format!("btn-view-list-{pane_id}"),
                    icons::LIST_UL,
                    search.view == FileViewMode::List,
                    Box::new({
                        let entity = entity.clone();
                        let mut next = search.clone();
                        next.view = FileViewMode::List;
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                this.navigate(TeldriveRoute::Files(next.clone()), true, cx);
                            });
                        }
                    }),
                ))
                .child(toggle_icon_btn(
                    format!("btn-view-grid-{pane_id}"),
                    icons::LAYOUT_HEADER_CELLS,
                    search.view == FileViewMode::Grid,
                    Box::new({
                        let entity = entity.clone();
                        let mut next = search.clone();
                        next.view = FileViewMode::Grid;
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                this.navigate(TeldriveRoute::Files(next.clone()), true, cx);
                            });
                        }
                    }),
                )),
        );

    let card = Card::new()
        .flex_1()
        .h_full()
        .min_h_0()
        .p(px(0.0))
        .gap(px(0.0))
        .overflow_hidden()
        .child(toolbar);

    if is_loading {
        return card
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .min_h(px(320.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Spinner::new().lg()),
            )
            .into_any_element();
    }

    if items.is_empty() {
        let (empty_title, empty_hint) = if search.recent {
            (
                "No recent files",
                "Files you open or modify will appear here.",
            )
        } else if search.bookmarked {
            (
                "No bookmarks yet",
                "Bookmark files or folders for quick access.",
            )
        } else {
            (
                "This folder is empty",
                "Upload files or create a new folder to get started.",
            )
        };
        return card
            .child(render_file_browser_empty_state(empty_title, empty_hint, cx))
            .into_any_element();
    }
    let preview_items: Vec<crate::preview::PreviewItem> = items
        .iter()
        .filter_map(|f| {
            crate::preview::classify_file(&f.name, f.mime_type.as_deref(), f.kind).map(|kind| {
                crate::preview::PreviewItem {
                    id: f.id,
                    name: f.name.clone(),
                    mime_type: f.mime_type.clone(),
                    size: f.size,
                    kind,
                }
            })
        })
        .collect();

    if search.view == FileViewMode::Grid {
        let mut grid = div()
            .p(px(16.0))
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(12.0));
        for (idx, file) in items.iter().enumerate() {
            let is_folder = file.kind == FileKind::Folder;
            let file_kind = file.kind;
            let file_id = file.id;
            let icon_path = file_type_icon(&file.name, file.mime_type.as_deref(), is_folder);
            let thumb_img = crate::thumbs::request_thumbnail(
                app,
                file,
                app.pref_thumbnail_width as u32,
                cx,
            );
            let size_text = file
                .size
                .map(format_bytes)
                .unwrap_or_else(|| "Folder".to_string());
            let file_name = file.name.clone();
            let id_str = file.id.to_string();
            let selected = app.selected_ids.contains(&id_str);
            let folder_target = if is_folder {
                let base = search.path.trim_end_matches('/');
                Some(format!("{base}/{}", file.name))
            } else {
                None
            };

            grid = grid.child(
                div()
                    .id(SharedString::from(format!("grid-file-{pane_id}-{idx}")))
                    .relative()
                    .w(px(196.0))
                    .p(px(8.0))
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(if selected {
                        c.accent
                    } else {
                        gpui::transparent_black()
                    })
                    .when(selected, |d| d.bg(accent_soft_bg))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .on_hover({
                        let entity = entity.clone();
                        let next = search.clone();
                        let folder_target = folder_target.clone();
                        move |hovered, _, cx| {
                            if is_primary && let Some(ref path) = folder_target {
                                if *hovered {
                                    let mut target = next.clone();
                                    target.path = path.clone();
                                    target.parent_id = Some(file_id);
                                    entity.update(cx, |this, cx| {
                                        this.preload_intent(&TeldriveRoute::Files(target), cx);
                                    });
                                } else {
                                    entity.update(cx, |this, cx| {
                                        this.cancel_preload_intent(cx);
                                    });
                                }
                            }
                        }
                    })
                    .on_click({
                        let entity = entity.clone();
                        let id_s = id_str.clone();
                        let fname = file_name.clone();
                        let next = search.clone();
                        let preview_items = preview_items.clone();
                        move |event, _, cx| {
                            let is_double = event.click_count() >= 2;
                            let multi = event.modifiers().control || event.modifiers().platform;
                            entity.update(cx, |this, cx| {
                                if is_double {
                                    if let Some(ref path) = folder_target {
                                        if is_primary {
                                            let mut target = next.clone();
                                            target.path = path.clone();
                                            target.parent_id = Some(file_id);
                                            this.navigate(TeldriveRoute::Files(target), false, cx);
                                        } else {
                                            this.split_secondary_path = path.clone();
                                            let mut route_next =
                                                match this.router.read(cx).current().clone() {
                                                    TeldriveRoute::Files(f) => f,
                                                    _ => next.clone(),
                                                };
                                            route_next.secondary_parent_id = Some(file_id);
                                            this.navigate(
                                                TeldriveRoute::Files(route_next),
                                                true,
                                                cx,
                                            );
                                        }
                                    } else if let Some(p_idx) =
                                        preview_items.iter().position(|p| p.id == file_id)
                                    {
                                        this.open_preview(preview_items.clone(), p_idx, cx);
                                    }
                                } else if multi {
                                    this.toggle_select_entry(
                                        id_s.clone(),
                                        fname.clone(),
                                        file_kind,
                                        cx,
                                    );
                                } else {
                                    this.select_single_entry(
                                        id_s.clone(),
                                        fname.clone(),
                                        file_kind,
                                        cx,
                                    );
                                }
                            });
                        }
                    })
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(118.0))
                            .rounded(px(8.0))
                            .overflow_hidden()
                            .bg(accent_soft_bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .map(|d| {
                                if let Some(img) = thumb_img.clone() {
                                    d.child(
                                        gpui::img(img)
                                            .size_full()
                                            .object_fit(gpui::ObjectFit::Cover),
                                    )
                                } else {
                                    d.child(icon_svg(icon_path, 34.0, c.accent))
                                }
                            })
                            .child(
                                div()
                                    .absolute()
                                    .top(px(8.0))
                                    .left(px(8.0))
                                    .child(
                                        Checkbox::new(SharedString::from(format!(
                                            "grid-chk-{pane_id}-{idx}"
                                        )))
                                        .checked(selected)
                                        .on_change({
                                            let entity = entity.clone();
                                            let id_s = id_str.clone();
                                            let fname = file_name.clone();
                                            move |_, _, cx| {
                                                entity.update(cx, |this, cx| {
                                                    this.toggle_select_entry(
                                                        id_s.clone(),
                                                        fname.clone(),
                                                        file_kind,
                                                        cx,
                                                    );
                                                });
                                            }
                                        }),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(c.foreground)
                            .truncate()
                            .child(file_name),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .text_size(px(11.0))
                            .text_color(c.muted)
                            .child(format_date(&file.mod_time))
                            .child(size_text),
                    ),
            );
        }
        return card
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .id(SharedString::from(format!("fb-grid-scroll-{pane_id}")))
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&app.files_scroll)
                            .child(grid)
                            .when_some(next_cursor.clone(), |d, cursor| {
                                let scope_key = format!("files:{}", search.scope_key());
                                let is_loading_more = app.loading_more_keys.contains(&scope_key);
                                let entity = entity.clone();
                                let search_next = search.clone();
                                d.child(
                                    div()
                                        .w_full()
                                        .py(px(14.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "load-more-grid-{pane_id}"
                                            )))
                                            .label(if is_loading_more {
                                                "Loading…"
                                            } else {
                                                "Load more"
                                            })
                                            .secondary()
                                            .with_size(HeroSize::Sm)
                                            .disabled(is_loading_more)
                                            .on_click(move |_, _, cx| {
                                                let cursor = cursor.clone();
                                                let scope_key = scope_key.clone();
                                                let search_next = search_next.clone();
                                                entity.update(cx, |this, cx| {
                                                    if !this.loading_more_keys.insert(scope_key.clone()) {
                                                        return;
                                                    }
                                                    let api = this.api.clone();
                                                    let qkey = queries::keys::files(&search_next.scope_key());
                                                    cx.notify();
                                                    cx.spawn(async move |this, cx| {
                                                        let res = gpui_tanstack::tokio_runtime()
                                                            .spawn(queries::fetch_files_page(
                                                                api,
                                                                search_next,
                                                                cursor,
                                                            ))
                                                            .await;
                                                        let _ = this.update(cx, |app, cx| {
                                                            app.loading_more_keys.remove(&scope_key);
                                                            match res {
                                                                Ok(Ok(page)) => {
                                                                    app.query_client.update(cx, |qc, cx| {
                                                                        queries::merge_files_page(
                                                                            qc, qkey, page, cx,
                                                                        );
                                                                    });
                                                                }
                                                                Ok(Err(e)) => app.set_toast(
                                                                    format!("Load more failed: {}", e.message),
                                                                    cx,
                                                                ),
                                                                Err(e) => app.set_toast(
                                                                    format!("Load more failed: {e}"),
                                                                    cx,
                                                                ),
                                                            }
                                                            cx.notify();
                                                        });
                                                    })
                                                    .detach();
                                                });
                                            }),
                                        ),
                                )
                            }),
                    )
                    .child(Scrollbar::vertical(&app.files_scroll).mode(ScrollbarMode::Always)),
            )
            .into_any_element();
    }

    // List view: exact 3-column `ListFile` matching `file-browser.tsx`
    let mut list_body = div()
        .id(SharedString::from(format!("fb-list-scroll-{pane_id}")))
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&app.files_scroll)
        .flex()
        .flex_col();
    for (idx, file) in items.iter().enumerate() {
        let is_folder = file.kind == FileKind::Folder;
        let file_kind = file.kind;
        let icon_path = file_type_icon(&file.name, file.mime_type.as_deref(), is_folder);
        let thumb_img = crate::thumbs::request_thumbnail(
            app,
            file,
            (app.pref_thumbnail_width as u32).min(160),
            cx,
        );
        let size_text = file
            .size
            .map(format_bytes)
            .unwrap_or_else(|| "Folder".to_string());
        let file_id = file.id;
        let id_str = file.id.to_string();
        let selected = app.selected_ids.contains(&id_str);
        let file_name = file.name.clone();
        let is_last = idx + 1 == items.len();
        let folder_target = if is_folder {
            let base = search.path.trim_end_matches('/');
            Some(format!("{base}/{}", file.name))
        } else {
            None
        };

        list_body = list_body.child(
            div()
                .id(SharedString::from(format!("file-row-{pane_id}-{idx}")))
                .min_h(px(56.0))
                .px(px(16.0))
                .py(px(8.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(14.0))
                .when(!is_last, |d| d.border_b_1().border_color(c.border))
                .when(selected, |d| d.bg(accent_soft_bg))
                .hover(move |s| s.bg(hover_bg))
                .child(
                    Checkbox::new(SharedString::from(format!("row-chk-{pane_id}-{idx}")))
                        .checked(selected)
                        .on_change({
                            let entity = entity.clone();
                            let id_s = id_str.clone();
                            let fname = file_name.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    this.toggle_select_entry(
                                        id_s.clone(),
                                        fname.clone(),
                                        file_kind,
                                        cx,
                                    );
                                });
                            }
                        }),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("row-open-{pane_id}-{idx}")))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .cursor_pointer()
                        .on_hover({
                            let entity = entity.clone();
                            let next = search.clone();
                            let folder_target = folder_target.clone();
                            move |hovered, _, cx| {
                                if is_primary && let Some(ref path) = folder_target {
                                    if *hovered {
                                        let mut target = next.clone();
                                        target.path = path.clone();
                                        target.parent_id = Some(file_id);
                                        entity.update(cx, |this, cx| {
                                            this.preload_intent(&TeldriveRoute::Files(target), cx);
                                        });
                                    } else {
                                        entity.update(cx, |this, cx| {
                                            this.cancel_preload_intent(cx);
                                        });
                                    }
                                }
                            }
                        })
                        .on_click({
                            let entity = entity.clone();
                            let id_s = id_str.clone();
                            let fname = file_name.clone();
                            let next = search.clone();
                            let preview_items = preview_items.clone();
                            move |event, _, cx| {
                                let is_double = event.click_count() >= 2;
                                let multi =
                                    event.modifiers().control || event.modifiers().platform;
                                entity.update(cx, |this, cx| {
                                    if is_double {
                                        if let Some(ref path) = folder_target {
                                            if is_primary {
                                                let mut target = next.clone();
                                                target.path = path.clone();
                                                target.parent_id = Some(file_id);
                                                this.navigate(
                                                    TeldriveRoute::Files(target),
                                                    false,
                                                    cx,
                                                );
                                            } else {
                                                this.split_secondary_path = path.clone();
                                                let mut route_next =
                                                    match this.router.read(cx).current().clone() {
                                                        TeldriveRoute::Files(f) => f,
                                                        _ => next.clone(),
                                                    };
                                                route_next.secondary_parent_id = Some(file_id);
                                                this.navigate(
                                                    TeldriveRoute::Files(route_next),
                                                    true,
                                                    cx,
                                                );
                                            }
                                        } else if let Some(p_idx) =
                                            preview_items.iter().position(|p| p.id == file_id)
                                        {
                                            this.open_preview(preview_items.clone(), p_idx, cx);
                                        }
                                    } else if multi {
                                        this.toggle_select_entry(
                                            id_s.clone(),
                                            fname.clone(),
                                            file_kind,
                                            cx,
                                        );
                                    } else {
                                        this.select_single_entry(
                                            id_s.clone(),
                                            fname.clone(),
                                            file_kind,
                                            cx,
                                        );
                                    }
                                });
                            }
                        })
                        .child(
                            div()
                                .size(px(36.0))
                                .flex_shrink_0()
                                .rounded(px(8.0))
                                .overflow_hidden()
                                .bg(accent_soft_bg)
                                .flex()
                                .items_center()
                                .justify_center()
                                .map(|d| {
                                    if let Some(img) = thumb_img.clone() {
                                        d.child(
                                            gpui::img(img)
                                                .size_full()
                                                .object_fit(gpui::ObjectFit::Cover),
                                        )
                                    } else {
                                        d.child(icon_svg(icon_path, 18.0, c.accent))
                                    }
                                }),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(14.0))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(c.foreground)
                                        .truncate()
                                        .child(file_name),
                                )
                                .when(file.encryption && app.pref_show_encryption, |d| {
                                    d.child(icon_svg(icons::LOCK, 12.0, c.muted))
                                }),
                        ),
                )
                .when(show_size_col, |row| {
                    row.child(
                        div()
                            .w(px(100.0))
                            .text_size(px(12.0))
                            .text_color(c.muted)
                            .child(size_text),
                    )
                })
                .when(show_mod_col, |row| {
                    row.child(
                        div()
                            .w(px(140.0))
                            .text_size(px(12.0))
                            .text_color(c.muted)
                            .child(format_date(&file.mod_time)),
                    )
                }),
        );
    }

    if let Some(cursor) = next_cursor {
        let scope_key = format!("files:{}", search.scope_key());
        let is_loading_more = app.loading_more_keys.contains(&scope_key);
        let entity = entity.clone();
        let search_next = search.clone();
        list_body = list_body.child(
            div()
                .w_full()
                .py(px(14.0))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Button::new(SharedString::from(format!("load-more-list-{pane_id}")))
                        .label(if is_loading_more {
                            "Loading…"
                        } else {
                            "Load more"
                        })
                        .secondary()
                        .with_size(HeroSize::Sm)
                        .disabled(is_loading_more)
                        .on_click(move |_, _, cx| {
                            let cursor = cursor.clone();
                            let scope_key = scope_key.clone();
                            let search_next = search_next.clone();
                            entity.update(cx, |this, cx| {
                                if !this.loading_more_keys.insert(scope_key.clone()) {
                                    return;
                                }
                                let api = this.api.clone();
                                let qkey = queries::keys::files(&search_next.scope_key());
                                cx.notify();
                                cx.spawn(async move |this, cx| {
                                    let res = gpui_tanstack::tokio_runtime()
                                        .spawn(queries::fetch_files_page(api, search_next, cursor))
                                        .await;
                                    let _ = this.update(cx, |app, cx| {
                                        app.loading_more_keys.remove(&scope_key);
                                        match res {
                                            Ok(Ok(page)) => {
                                                app.query_client.update(cx, |qc, cx| {
                                                    queries::merge_files_page(qc, qkey, page, cx);
                                                });
                                            }
                                            Ok(Err(e)) => app.set_toast(
                                                format!("Load more failed: {}", e.message),
                                                cx,
                                            ),
                                            Err(e) => app.set_toast(
                                                format!("Load more failed: {e}"),
                                                cx,
                                            ),
                                        }
                                        cx.notify();
                                    });
                                })
                                .detach();
                            });
                        }),
                ),
        );
    }

    card.child(
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(list_body)
            .child(Scrollbar::vertical(&app.files_scroll).mode(ScrollbarMode::Always)),
    )
    .into_any_element()
}

fn render_search(
    app: &mut TeldriveApp,
    params: SearchParams,
    window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let vw: f32 = window.viewport_size().width.into();
    let api = app.api.clone();
    let snap = app
        .query_client
        .update(cx, |qc, cx| queries::ensure_search(qc, api, &params, cx));
    let hero_theme = cx.hero_theme();
    let c = hero_theme.colors;
    let accent_soft_bg = theme::accent_tint_10(c.accent);
    let hover_bg = theme::default_hover_tint(c.default);
    let entity = cx.entity();

    let is_loading = snap.data.is_none() && snap.error.is_none();
    let items = snap
        .data
        .as_ref()
        .map(|d| d.items.clone())
        .unwrap_or_default();

    let filter_count = usize::from(params.category.is_some())
        + usize::from(params.kind.is_some())
        + usize::from(params.encrypted.is_some());

    let filters_open = app.search_filters_open;

    // Active filter chips bar
    let mut chips_bar = div().flex().flex_row().flex_wrap().items_center().gap(px(6.0));
    if let Some(k) = params.kind {
        let lbl = if k == FileKind::Folder {
            "Type: Folders ×"
        } else {
            "Type: Files ×"
        };
        chips_bar = chips_bar.child(
            div()
                .id("sf-chip-kind")
                .cursor_pointer()
                .on_click({
                    let entity = entity.clone();
                    let mut next = params.clone();
                    next.kind = None;
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            this.navigate(TeldriveRoute::Search(next.clone()), true, cx);
                        });
                    }
                })
                .child(Chip::new(lbl).soft().accent().with_size(HeroSize::Sm)),
        );
    }
    if let Some(enc) = params.encrypted {
        let lbl = if enc {
            "Encrypted ×"
        } else {
            "Unencrypted ×"
        };
        chips_bar = chips_bar.child(
            div()
                .id("sf-chip-enc")
                .cursor_pointer()
                .on_click({
                    let entity = entity.clone();
                    let mut next = params.clone();
                    next.encrypted = None;
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            this.navigate(TeldriveRoute::Search(next.clone()), true, cx);
                        });
                    }
                })
                .child(Chip::new(lbl).soft().accent().with_size(HeroSize::Sm)),
        );
    }
    if let Some(cat) = params.category {
        let lbl = format!("Category: {} ×", category_label(cat));
        chips_bar = chips_bar.child(
            div()
                .id("sf-chip-cat")
                .cursor_pointer()
                .on_click({
                    let entity = entity.clone();
                    let mut next = params.clone();
                    next.category = None;
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            this.navigate(TeldriveRoute::Search(next.clone()), true, cx);
                        });
                    }
                })
                .child(Chip::new(lbl).soft().accent().with_size(HeroSize::Sm)),
        );
    }

    let heading_text = if params.query.trim().is_empty() {
        "Search results".to_string()
    } else {
        format!("Results for \"{}\"", params.query.trim())
    };

    let toolbar = div()
        .relative()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .px(px(16.0))
        .py(px(12.0))
        .border_b_1()
        .border_color(c.border)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(icon_svg(icons::MAGNIFIER, 15.0, c.muted))
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(c.foreground)
                        .child(heading_text),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    Popover::new("search-filters-popover")
                        .anchor(Anchor::TopRight)
                        .open(filters_open)
                        .on_open_change({
                            let entity = entity.clone();
                            move |open, _, cx| {
                                let open = *open;
                                entity.update(cx, |this, cx| {
                                    this.search_filters_open = open;
                                    cx.notify();
                                });
                            }
                        })
                        .w(px(300.0))
                        .p(px(14.0))
                        .gap(px(12.0))
                        .trigger_with(move |_is_open, _, _| {
                            Button::new("btn-search-filters")
                                .label(if filter_count > 0 {
                                    format!("Filters ({filter_count})")
                                } else {
                                    "Filters".to_string()
                                })
                                .secondary()
                                .with_size(HeroSize::Sm)
                                .into_any_element()
                        })
                        .content({
                            let entity = entity.clone();
                            let params = params.clone();
                            move |_, _, _| {
                                let kind_opts: [(Option<FileKind>, &str); 3] = [
                                    (None, "All"),
                                    (Some(FileKind::File), "Files"),
                                    (Some(FileKind::Folder), "Folders"),
                                ];
                                let kind_idx = kind_opts
                                    .iter()
                                    .position(|(k, _)| *k == params.kind)
                                    .unwrap_or(0);
                                let kind_row = Select::new(
                                    "select-sf-kind",
                                    kind_opts.iter().map(|(_, l)| SharedString::from(*l)).collect(),
                                )
                                .selected(Some(kind_idx))
                                .on_select({
                                    let entity = entity.clone();
                                    let base = params.clone();
                                    move |idx, _, cx| {
                                        if let Some(&(k, _)) = kind_opts.get(*idx) {
                                            let mut next = base.clone();
                                            next.kind = k;
                                            entity.update(cx, |this, cx| {
                                                this.navigate(
                                                    TeldriveRoute::Search(next.clone()),
                                                    true,
                                                    cx,
                                                );
                                            });
                                        }
                                    }
                                });

                                let enc_opts: [(Option<bool>, &str); 3] = [
                                    (None, "All"),
                                    (Some(true), "Encrypted"),
                                    (Some(false), "Unencrypted"),
                                ];
                                let enc_idx = enc_opts
                                    .iter()
                                    .position(|(e, _)| *e == params.encrypted)
                                    .unwrap_or(0);
                                let enc_row = Select::new(
                                    "select-sf-enc",
                                    enc_opts.iter().map(|(_, l)| SharedString::from(*l)).collect(),
                                )
                                .selected(Some(enc_idx))
                                .on_select({
                                    let entity = entity.clone();
                                    let base = params.clone();
                                    move |idx, _, cx| {
                                        if let Some(&(enc, _)) = enc_opts.get(*idx) {
                                            let mut next = base.clone();
                                            next.encrypted = enc;
                                            entity.update(cx, |this, cx| {
                                                this.navigate(
                                                    TeldriveRoute::Search(next.clone()),
                                                    true,
                                                    cx,
                                                );
                                            });
                                        }
                                    }
                                });

                                let cats: [(Option<FileCategory>, &str); 7] = [
                                    (None, "All"),
                                    (Some(FileCategory::Video), "Videos"),
                                    (Some(FileCategory::Image), "Images"),
                                    (Some(FileCategory::Audio), "Audio"),
                                    (Some(FileCategory::Document), "Documents"),
                                    (Some(FileCategory::Archive), "Archives"),
                                    (Some(FileCategory::Other), "Other"),
                                ];
                                let cat_idx = cats
                                    .iter()
                                    .position(|(cat, _)| *cat == params.category)
                                    .unwrap_or(0);
                                let cat_row = Select::new(
                                    "select-sf-cat",
                                    cats.iter().map(|(_, l)| SharedString::from(*l)).collect(),
                                )
                                .selected(Some(cat_idx))
                                .on_select({
                                    let entity = entity.clone();
                                    let base = params.clone();
                                    move |idx, _, cx| {
                                        if let Some(&(cat, _)) = cats.get(*idx) {
                                            let mut next = base.clone();
                                            next.category = cat;
                                            entity.update(cx, |this, cx| {
                                                this.navigate(
                                                    TeldriveRoute::Search(next.clone()),
                                                    true,
                                                    cx,
                                                );
                                            });
                                        }
                                    }
                                });

                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(12.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .font_weight(gpui::FontWeight::MEDIUM)
                                                    .text_color(c.muted)
                                                    .child("Type"),
                                            )
                                            .child(kind_row),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .font_weight(gpui::FontWeight::MEDIUM)
                                                    .text_color(c.muted)
                                                    .child("Encryption"),
                                            )
                                            .child(enc_row),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .font_weight(gpui::FontWeight::MEDIUM)
                                                    .text_color(c.muted)
                                                    .child("Category"),
                                            )
                                            .child(cat_row),
                                    )
                            }
                        })
                ),
        );

    let mut card = Card::new()
        .flex_1()
        .h_full()
        .min_h_0()
        .p(px(0.0))
        .gap(px(0.0))
        .overflow_hidden()
        .child(toolbar);

    if filter_count > 0 {
        card = card.child(
            div()
                .px(px(16.0))
                .py(px(8.0))
                .border_b_1()
                .border_color(c.border)
                .child(chips_bar),
        );
    }

    if let Some(err) = &snap.error {
        if snap.data.is_none() {
            card = card.child(
                div().p(px(16.0)).child(
                    Alert::new()
                        .danger()
                        .title("Search failed")
                        .description(err.message.clone()),
                ),
            );
            return card.into_any_element();
        }
    }

    if is_loading {
        card = card.child(
            div()
                .flex_1()
                .w_full()
                .min_h(px(320.0))
                .flex()
                .items_center()
                .justify_center()
                .child(Spinner::new().lg()),
        );
        return card.into_any_element();
    }

    if items.is_empty() {
        card = card.child(render_file_browser_empty_state(
            "No matching files",
            "Try a different search query or adjust your filters.",
            cx,
        ));
        return card.into_any_element();
    }

    let show_size_col = vw >= 640.0;
    let show_mod_col = vw >= 1024.0;
    let mut list_body = div()
        .id("search-list-scroll")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&app.search_scroll)
        .flex()
        .flex_col();
    for (idx, file) in items.iter().enumerate() {
        let is_folder = file.kind == FileKind::Folder;
        let file_kind = file.kind;
        let file_id = file.id;
        let id_str = file.id.to_string();
        let selected = app.selected_ids.contains(&id_str);
        let file_name = file.name.clone();
        let icon_path = file_type_icon(&file.name, file.mime_type.as_deref(), is_folder);
        let size_text = file
            .size
            .map(format_bytes)
            .unwrap_or_else(|| "Folder".to_string());
        let parent_dir = file.parent_path.clone().unwrap_or_else(|| "/".to_string());
        let is_last = idx + 1 == items.len();

        list_body = list_body.child(
            div()
                .id(SharedString::from(format!("search-row-{idx}")))
                .min_h(px(56.0))
                .px(px(16.0))
                .py(px(8.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(14.0))
                .when(!is_last, |d| d.border_b_1().border_color(c.border))
                .when(selected, |d| d.bg(accent_soft_bg))
                .hover(move |s| s.bg(hover_bg))
                .child(
                    Checkbox::new(SharedString::from(format!("search-chk-{idx}")))
                        .checked(selected)
                        .on_change({
                            let entity = entity.clone();
                            let id_s = id_str.clone();
                            let fname = file_name.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    this.toggle_select_entry(
                                        id_s.clone(),
                                        fname.clone(),
                                        file_kind,
                                        cx,
                                    );
                                });
                            }
                        }),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("search-open-{idx}")))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .cursor_pointer()
                        .on_click({
                            let entity = entity.clone();
                            let id_s = id_str.clone();
                            let fname = file_name.clone();
                            let pdir = parent_dir.clone();
                            move |event, _, cx| {
                                let is_double = event.click_count() >= 2;
                                let multi =
                                    event.modifiers().control || event.modifiers().platform;
                                entity.update(cx, |this, cx| {
                                    if is_double && is_folder {
                                        let base = pdir.trim_end_matches('/');
                                        let path = format!("{base}/{fname}");
                                        this.navigate(
                                            TeldriveRoute::Files(FilesSearch {
                                                path,
                                                parent_id: Some(file_id),
                                                ..FilesSearch::default()
                                            }),
                                            false,
                                            cx,
                                        );
                                    } else if !is_double {
                                        if multi {
                                            this.toggle_select_entry(
                                                id_s.clone(),
                                                fname.clone(),
                                                file_kind,
                                                cx,
                                            );
                                        } else {
                                            this.select_single_entry(
                                                id_s.clone(),
                                                fname.clone(),
                                                file_kind,
                                                cx,
                                            );
                                        }
                                    }
                                });
                            }
                        })
                        .child(
                            div()
                                .size(px(36.0))
                                .flex_shrink_0()
                                .rounded(px(8.0))
                                .bg(accent_soft_bg)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon_svg(icon_path, 18.0, c.accent)),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_size(px(14.0))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(c.foreground)
                                        .truncate()
                                        .child(file_name),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(c.muted)
                                        .truncate()
                                        .child(parent_dir),
                                ),
                        ),
                )
                .when(show_size_col, |row| {
                    row.child(
                        div()
                            .w(px(100.0))
                            .text_size(px(12.0))
                            .text_color(c.muted)
                            .child(size_text),
                    )
                })
                .when(show_mod_col, |row| {
                    row.child(
                        div()
                            .w(px(140.0))
                            .text_size(px(12.0))
                            .text_color(c.muted)
                            .child(format_date(&file.mod_time)),
                    )
                }),
        );
    }

    if let Some(cursor) = snap.data.as_ref().and_then(|d| d.next_cursor.as_ref()).map(|c| c.to_string()) {
        let scope_key = format!("search:{}", params.scope_key());
        let is_loading_more = app.loading_more_keys.contains(&scope_key);
        let entity = entity.clone();
        let params_next = params.clone();
        list_body = list_body.child(
            div()
                .w_full()
                .py(px(14.0))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Button::new("load-more-search")
                        .label(if is_loading_more { "Loading…" } else { "Load more" })
                        .secondary()
                        .with_size(HeroSize::Sm)
                        .disabled(is_loading_more)
                        .on_click(move |_, _, cx| {
                            let cursor = cursor.clone();
                            let scope_key = scope_key.clone();
                            let params_next = params_next.clone();
                            entity.update(cx, |this, cx| {
                                if !this.loading_more_keys.insert(scope_key.clone()) {
                                    return;
                                }
                                let api = this.api.clone();
                                let qkey = queries::keys::search(&params_next.scope_key());
                                cx.notify();
                                cx.spawn(async move |this, cx| {
                                    let res = gpui_tanstack::tokio_runtime()
                                        .spawn(queries::fetch_search_page(api, params_next, cursor))
                                        .await;
                                    let _ = this.update(cx, |app, cx| {
                                        app.loading_more_keys.remove(&scope_key);
                                        match res {
                                            Ok(Ok(page)) => {
                                                app.query_client.update(cx, |qc, cx| {
                                                    queries::merge_files_page(qc, qkey, page, cx);
                                                });
                                            }
                                            Ok(Err(e)) => app.set_toast(
                                                format!("Load more failed: {}", e.message),
                                                cx,
                                            ),
                                            Err(e) => app.set_toast(
                                                format!("Load more failed: {e}"),
                                                cx,
                                            ),
                                        }
                                        cx.notify();
                                    });
                                })
                                .detach();
                            });
                        }),
                ),
        );
    }

    card.child(
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(list_body)
            .child(Scrollbar::vertical(&app.search_scroll).mode(ScrollbarMode::Always)),
    )
    .into_any_element()
}

fn render_shared_browser(
    app: &mut TeldriveApp,
    params: SharedBrowseParams,
    is_shared_with_me: bool,
    window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let vw: f32 = window.viewport_size().width.into();
    let api = app.api.clone();
    let hero_theme = cx.hero_theme();
    let c = hero_theme.colors;
    let accent_soft_bg = theme::accent_tint_10(c.accent);
    let hover_bg = theme::default_hover_tint(c.default);
    let entity = cx.entity();

    let root_label = if is_shared_with_me {
        "Shared with me"
    } else {
        "Shared"
    };
    let make_route = move |p: SharedBrowseParams| {
        if is_shared_with_me {
            TeldriveRoute::SharedWithMe(p)
        } else {
            TeldriveRoute::Shared(p)
        }
    };

    // Fetch either a nested shared folder or the root shared list
    let (items, permissions, is_loading, error_msg): (
        Vec<FileEntry>,
        Vec<Option<SharePermission>>,
        bool,
        Option<String>,
    ) = if let Some(pid) = params.parent_id {
        let snap = app
            .query_client
            .update(cx, |qc, cx| queries::ensure_shared_folder(qc, api, pid, cx));
        let loading = snap.data.is_none() && snap.error.is_none();
        let err = snap.error.as_ref().map(|e| e.message.clone());
        let list = snap
            .data
            .as_ref()
            .map(|d| d.items.clone())
            .unwrap_or_default();
        let perms = vec![None; list.len()];
        (list, perms, loading, err)
    } else if is_shared_with_me {
        let snap = app
            .query_client
            .update(cx, |qc, cx| queries::ensure_shared_with_me(qc, api, cx));
        let loading = snap.data.is_none() && snap.error.is_none();
        let err = snap.error.as_ref().map(|e| e.message.clone());
        let mut list = Vec::new();
        let mut perms = Vec::new();
        if let Some(entries) = &snap.data {
            for entry in entries.iter() {
                list.push(entry.file.clone());
                perms.push(Some(entry.permission));
            }
        }
        (list, perms, loading, err)
    } else {
        let snap = app
            .query_client
            .update(cx, |qc, cx| queries::ensure_shared(qc, api, cx));
        let loading = snap.data.is_none() && snap.error.is_none();
        let err = snap.error.as_ref().map(|e| e.message.clone());
        let list = snap.data.as_ref().map(|v| (**v).clone()).unwrap_or_default();
        let perms = vec![None; list.len()];
        (list, perms, loading, err)
    };

    // Breadcrumbs
    let mut crumbs = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .text_size(px(14.0))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(c.foreground)
        .child(
            div()
                .id("shared-crumb-root")
                .px(px(6.0))
                .py(px(3.0))
                .rounded(px(6.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click({
                    let entity = entity.clone();
                    let mut next = params.clone();
                    next.path = "/".to_string();
                    next.parent_id = None;
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            this.navigate(make_route(next.clone()), false, cx);
                        });
                    }
                })
                .child(icon_svg(icons::LINK, 15.0, c.muted))
                .child(root_label),
        );

    let segs: Vec<&str> = params
        .path
        .trim_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    for seg in segs {
        crumbs = crumbs
            .child(icon_svg(icons::CHEVRON_RIGHT, 12.0, c.muted))
            .child(div().px(px(6.0)).py(px(3.0)).child(seg.to_string()));
    }

    let toolbar = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .px(px(16.0))
        .py(px(12.0))
        .border_b_1()
        .border_color(c.border)
        .child(crumbs)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    Button::new("shared-open-link-btn")
                        .label("Open share link")
                        .secondary()
                        .with_size(HeroSize::Sm)
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    this.public_share_loaded = None;
                                    this.public_share_error = None;
                                    this.public_share_loading = false;
                                    this.active_modal = Some(crate::ActiveModal::OpenShareLink);
                                    cx.notify();
                                });
                            }
                        }),
                )
                .child({
                    let active = params.view == FileViewMode::List;
                    let fg = if active { c.foreground } else { c.muted };
                    div()
                        .id("shared-view-list")
                        .size(px(32.0))
                        .rounded_full()
                        .when(active, |d| d.bg(c.default))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| if active { s.opacity(0.88) } else { s.bg(hover_bg) })
                        .on_click({
                            let entity = entity.clone();
                            let mut next = params.clone();
                            next.view = FileViewMode::List;
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    this.navigate(make_route(next.clone()), true, cx);
                                });
                            }
                        })
                        .child(icon_svg(icons::LIST_UL, 15.0, fg))
                })
                .child({
                    let active = params.view == FileViewMode::Grid;
                    let fg = if active { c.foreground } else { c.muted };
                    div()
                        .id("shared-view-grid")
                        .size(px(32.0))
                        .rounded_full()
                        .when(active, |d| d.bg(c.default))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| if active { s.opacity(0.88) } else { s.bg(hover_bg) })
                        .on_click({
                            let entity = entity.clone();
                            let mut next = params.clone();
                            next.view = FileViewMode::Grid;
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    this.navigate(make_route(next.clone()), true, cx);
                                });
                            }
                        })
                        .child(icon_svg(icons::LAYOUT_HEADER_CELLS, 15.0, fg))
                }),
        );

    let card = Card::new()
        .flex_1()
        .h_full()
        .min_h_0()
        .p(px(0.0))
        .gap(px(0.0))
        .overflow_hidden()
        .child(toolbar);

    if let Some(err) = error_msg {
        if items.is_empty() {
            return card
                .child(
                    div().p(px(16.0)).child(
                        Alert::new()
                            .danger()
                            .title("Unable to load shared items")
                            .description(err),
                    ),
                )
                .into_any_element();
        }
    }

    if is_loading {
        return card
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .min_h(px(320.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Spinner::new().lg()),
            )
            .into_any_element();
    }

    if items.is_empty() {
        return card
            .child(render_file_browser_empty_state(
                if is_shared_with_me {
                    "Nothing shared with you yet"
                } else {
                    "No shared files yet"
                },
                "Shared files and folders will appear here.",
                cx,
            ))
            .into_any_element();
    }

    let show_size_col = vw >= 640.0;
    let show_mod_col = vw >= 1024.0;

    if params.view == FileViewMode::Grid {
        let mut grid = div()
            .p(px(16.0))
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(12.0));
        for (idx, file) in items.iter().enumerate() {
            let is_folder = file.kind == FileKind::Folder;
            let file_id = file.id;
            let fname = file.name.clone();
            let icon_path = file_type_icon(&file.name, file.mime_type.as_deref(), is_folder);
            let size_text = file
                .size
                .map(format_bytes)
                .unwrap_or_else(|| "Folder".to_string());
            grid = grid.child(
                div()
                    .id(SharedString::from(format!("shared-grid-{idx}")))
                    .w(px(196.0))
                    .p(px(8.0))
                    .rounded(px(10.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .on_click({
                        let entity = entity.clone();
                        let mut next = params.clone();
                        let base = params.path.trim_end_matches('/');
                        next.path = format!("{base}/{fname}");
                        next.parent_id = Some(file_id);
                        let id_s = file_id.to_string();
                        let fkind = file.kind;
                        let fname_sel = fname.clone();
                        move |event, _, cx| {
                            let is_double = event.click_count() >= 2;
                            let multi = event.modifiers().control || event.modifiers().platform;
                            entity.update(cx, |this, cx| {
                                if is_double && is_folder {
                                    this.navigate(make_route(next.clone()), false, cx);
                                } else if !is_double {
                                    if multi {
                                        this.toggle_select_entry(
                                            id_s.clone(),
                                            fname_sel.clone(),
                                            fkind,
                                            cx,
                                        );
                                    } else {
                                        this.select_single_entry(
                                            id_s.clone(),
                                            fname_sel.clone(),
                                            fkind,
                                            cx,
                                        );
                                    }
                                }
                            });
                        }
                    })
                    .child(
                        div()
                            .w_full()
                            .h(px(118.0))
                            .rounded(px(8.0))
                            .bg(accent_soft_bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon_svg(icon_path, 34.0, c.accent)),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(c.foreground)
                            .truncate()
                            .child(file.name.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_between()
                            .text_size(px(11.0))
                            .text_color(c.muted)
                            .child(format_date(&file.mod_time))
                            .child(size_text),
                    ),
            );
        }
        return card
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .id("shared-grid-scroll")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&app.shared_scroll)
                            .child(grid),
                    )
                    .child(Scrollbar::vertical(&app.shared_scroll).mode(ScrollbarMode::Always)),
            )
            .into_any_element();
    }

    let mut list_body = div()
        .id("shared-list-scroll")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&app.shared_scroll)
        .flex()
        .flex_col();

    for (idx, file) in items.iter().enumerate() {
        let is_folder = file.kind == FileKind::Folder;
        let file_id = file.id;
        let fname = file.name.clone();
        let icon_path = file_type_icon(&file.name, file.mime_type.as_deref(), is_folder);
        let size_text = file
            .size
            .map(format_bytes)
            .unwrap_or_else(|| "Folder".to_string());
        let perm = permissions.get(idx).copied().flatten();
        let is_last = idx + 1 == items.len();

        list_body = list_body.child(
            div()
                .id(SharedString::from(format!("shared-row-{idx}")))
                .min_h(px(56.0))
                .px(px(16.0))
                .py(px(8.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(14.0))
                .when(!is_last, |d| d.border_b_1().border_color(c.border))
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click({
                    let entity = entity.clone();
                    let mut next = params.clone();
                    let base = params.path.trim_end_matches('/');
                    next.path = format!("{base}/{fname}");
                    next.parent_id = Some(file_id);
                    let id_s = file_id.to_string();
                    let fkind = file.kind;
                    let fname_sel = fname.clone();
                    move |event, _, cx| {
                        let is_double = event.click_count() >= 2;
                        let multi = event.modifiers().control || event.modifiers().platform;
                        entity.update(cx, |this, cx| {
                            if is_double && is_folder {
                                this.navigate(make_route(next.clone()), false, cx);
                            } else if !is_double {
                                if multi {
                                    this.toggle_select_entry(
                                        id_s.clone(),
                                        fname_sel.clone(),
                                        fkind,
                                        cx,
                                    );
                                } else {
                                    this.select_single_entry(
                                        id_s.clone(),
                                        fname_sel.clone(),
                                        fkind,
                                        cx,
                                    );
                                }
                            }
                        });
                    }
                })
                .child(
                    div()
                        .size(px(36.0))
                        .flex_shrink_0()
                        .rounded(px(8.0))
                        .bg(accent_soft_bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon_svg(icon_path, 18.0, c.accent)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(14.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(c.foreground)
                        .truncate()
                        .child(file.name.clone()),
                )
                .when_some(perm, |row, p| {
                    let lbl = match p {
                        SharePermission::Read => "Read",
                        SharePermission::Edit => "Edit",
                    };
                    row.child(
                        Chip::new(lbl)
                            .soft()
                            .color(if p == SharePermission::Edit {
                                HeroColor::Success
                            } else {
                                HeroColor::Accent
                            })
                            .with_size(HeroSize::Sm),
                    )
                })
                .when(show_size_col, |row| {
                    row.child(
                        div()
                            .w(px(100.0))
                            .text_size(px(12.0))
                            .text_color(c.muted)
                            .child(size_text),
                    )
                })
                .when(show_mod_col, |row| {
                    row.child(
                        div()
                            .w(px(140.0))
                            .text_size(px(12.0))
                            .text_color(c.muted)
                            .child(format_date(&file.mod_time)),
                    )
                }),
        );
    }

    card.child(
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(list_body)
            .child(Scrollbar::vertical(&app.shared_scroll).mode(ScrollbarMode::Always)),
    )
    .into_any_element()
}

fn render_trash(app: &mut TeldriveApp, cx: &mut Context<TeldriveApp>) -> AnyElement {
    let api = app.api.clone();
    let snap = app
        .query_client
        .update(cx, |qc, cx| queries::ensure_trash(qc, api, cx));
    let c = cx.hero_theme().colors;
    let accent_soft_bg = theme::accent_tint_10(c.accent);
    let entity = cx.entity();

    let is_empty = snap
        .data
        .as_ref()
        .map(|r| r.items.is_empty())
        .unwrap_or(true);

    let actions = vec![
        Button::new("btn-refresh-trash")
            .label("Refresh")
            .secondary()
            .with_size(HeroSize::Sm)
            .on_click({
                let entity = entity.clone();
                move |_, _, cx| {
                    entity.update(cx, |this, cx| {
                        this.query_client
                            .update(cx, |qc, cx| qc.invalidate_prefix(&["files", "trash"], cx));
                    });
                }
            })
            .into_any_element(),
        Button::new("btn-empty-trash")
            .label("Empty trash")
            .danger()
            .with_size(HeroSize::Sm)
            .disabled(is_empty)
            .on_click({
                let entity = entity.clone();
                move |_, _, cx| {
                    entity.update(cx, |this, cx| {
                        this.active_modal = Some(ActiveModal::ConfirmEmptyTrash);
                        cx.notify();
                    });
                }
            })
            .into_any_element(),
    ];

    let mut card = Card::new().p(px(0.0)).gap(px(0.0)).overflow_hidden();
    if let Some(err) = &snap.error {
        if snap.data.is_none() {
            card = card.p(px(16.0)).child(
                Alert::new()
                    .danger()
                    .title("Unable to load trash")
                    .description(err.message.clone()),
            );
        }
    } else if let Some(resp) = &snap.data {
        if resp.items.is_empty() {
            return div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(page_header(
                    "Trash",
                    "Restore deleted items or permanently purge them to reclaim space.",
                    actions,
                    cx,
                ))
                .child(
                    EmptyState::new("Trash is empty")
                        .description("Deleted files and folders will appear here."),
                )
                .into_any_element();
        } else {
            let len = resp.items.len();
            for (idx, file) in resp.items.iter().enumerate() {
                let fid: Uuid = file.id;
                let fname = file.name.clone();
                let is_folder = file.kind == FileKind::Folder;
                let icon_path = file_type_icon(&file.name, file.mime_type.as_deref(), is_folder);
                let is_last = idx + 1 == len;
                card = card.child(
                    div()
                        .id(SharedString::from(format!("trash-row-{idx}")))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .px(px(16.0))
                        .py(px(12.0))
                        .when(!is_last, |d| d.border_b_1().border_color(c.border))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .size(px(36.0))
                                        .flex_shrink_0()
                                        .rounded(px(8.0))
                                        .bg(accent_soft_bg)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(icon_svg(icon_path, 18.0, c.accent)),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(3.0))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .text_size(px(13.0))
                                                        .font_weight(gpui::FontWeight::MEDIUM)
                                                        .text_color(c.foreground)
                                                        .truncate()
                                                        .child(file.name.clone()),
                                                )
                                                .child(
                                                    Chip::new(if is_folder {
                                                        "Folder"
                                                    } else {
                                                        "File"
                                                    })
                                                    .soft()
                                                    .with_size(HeroSize::Sm),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(c.muted)
                                                .child(format!(
                                                    "Deleted on {} · {}{}",
                                                    format_date(&file.updated_at),
                                                    file.parent_path.as_deref().unwrap_or("/"),
                                                    file.size
                                                        .map(|s| format!(" · {}", format_bytes(s)))
                                                        .unwrap_or_default()
                                                )),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    Button::new(SharedString::from(format!("restore-{idx}")))
                                        .label("Restore")
                                        .secondary()
                                        .with_size(HeroSize::Sm)
                                        .on_click({
                                            let entity = entity.clone();
                                            move |_, _, cx| {
                                                entity.update(cx, |this, cx| {
                                                    let api = this.api.clone();
                                                    this.query_client.update(cx, |qc, cx| {
                                                        queries::mutate_restore_file(
                                                            qc, api, fid, cx,
                                                        );
                                                    });
                                                    this.set_toast("Restored file from trash", cx);
                                                });
                                            }
                                        }),
                                )
                                .child(
                                    Button::new(SharedString::from(format!("purge-{idx}")))
                                        .label("Delete forever")
                                        .danger()
                                        .with_size(HeroSize::Sm)
                                        .on_click({
                                            let entity = entity.clone();
                                            let fname = fname.clone();
                                            move |_, _, cx| {
                                                entity.update(cx, |this, cx| {
                                                    this.active_modal =
                                                        Some(ActiveModal::ConfirmPurge {
                                                            id: fid,
                                                            name: fname.clone(),
                                                        });
                                                    cx.notify();
                                                });
                                            }
                                        }),
                                ),
                        ),
                );
            }
            if let Some(cursor) = resp.next_cursor.as_ref().map(|c| c.to_string()) {
                let scope_key = "trash".to_string();
                let is_loading_more = app.loading_more_keys.contains(&scope_key);
                let entity = entity.clone();
                card = card.child(
                    div()
                        .w_full()
                        .py(px(14.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Button::new("load-more-trash")
                                .label(if is_loading_more { "Loading…" } else { "Load more" })
                                .secondary()
                                .with_size(HeroSize::Sm)
                                .disabled(is_loading_more)
                                .on_click(move |_, _, cx| {
                                    let cursor = cursor.clone();
                                    let scope_key = scope_key.clone();
                                    entity.update(cx, |this, cx| {
                                        if !this.loading_more_keys.insert(scope_key.clone()) {
                                            return;
                                        }
                                        let api = this.api.clone();
                                        let qkey = queries::keys::trash();
                                        cx.notify();
                                        cx.spawn(async move |this, cx| {
                                            let res = gpui_tanstack::tokio_runtime()
                                                .spawn(queries::fetch_trash_page(api, cursor))
                                                .await;
                                            let _ = this.update(cx, |app, cx| {
                                                app.loading_more_keys.remove(&scope_key);
                                                match res {
                                                    Ok(Ok(page)) => {
                                                        app.query_client.update(cx, |qc, cx| {
                                                            queries::merge_files_page(
                                                                qc, qkey, page, cx,
                                                            );
                                                        });
                                                    }
                                                    Ok(Err(e)) => app.set_toast(
                                                        format!("Load more failed: {}", e.message),
                                                        cx,
                                                    ),
                                                    Err(e) => app.set_toast(
                                                        format!("Load more failed: {e}"),
                                                        cx,
                                                    ),
                                                }
                                                cx.notify();
                                            });
                                        })
                                        .detach();
                                    });
                                }),
                        ),
                );
            }
        }
    } else {
        card = card.child(
            div()
                .w_full()
                .py(px(64.0))
                .flex()
                .items_center()
                .justify_center()
                .child(Spinner::new().lg()),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(page_header(
            "Trash",
            "Restore deleted items or permanently purge them to reclaim space.",
            actions,
            cx,
        ))
        .child(card)
        .into_any_element()
}

fn format_activity_type(raw: &str) -> String {
    match raw {
        "file_upload" => "File uploaded".to_string(),
        "file_delete" => "File deleted".to_string(),
        "file_restore" => "File restored".to_string(),
        "folder_create" => "Folder created".to_string(),
        "channel_create" => "Channel created".to_string(),
        "channel_select" => "Default channel changed".to_string(),
        other => {
            let mut s = other.replace('_', " ");
            if let Some(first) = s.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            s
        }
    }
}

fn render_storage(
    app: &mut TeldriveApp,
    window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let vw: f32 = window.viewport_size().width.into();
    let api = app.api.clone();
    let snap = app
        .query_client
        .update(cx, |qc, cx| queries::ensure_storage_stats(qc, api, cx));
    let c = cx.hero_theme().colors;
    let entity = cx.entity();

    let mut page = div().flex().flex_col().gap(px(20.0)).child(page_header(
        "Storage",
        "Overview of your Telegram storage, categories, channels, and cleanup opportunities.",
        vec![],
        cx,
    ));

    let Some(stats) = &snap.data else {
        if let Some(err) = &snap.error {
            return page
                .child(
                    Alert::new()
                        .danger()
                        .title("Unable to load storage statistics")
                        .description(err.message.clone()),
                )
                .into_any_element();
        }
        return page
            .child(
                Card::new().p(px(48.0)).child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Spinner::new().lg()),
                ),
            )
            .into_any_element();
    };

    let stat_card = |label: &str, value: String, detail: String| {
        Card::new()
            .flex_1()
            .min_w(px(180.0))
            .p(px(16.0))
            .gap(px(4.0))
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(c.muted)
                    .child(label.to_uppercase()),
            )
            .child(
                div()
                    .text_size(px(24.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(c.foreground)
                    .child(value),
            )
            .child(div().text_size(px(12.0)).text_color(c.muted).child(detail))
    };

    let selected_ch = stats.channels.iter().filter(|ch| ch.selected).count();
    let added_today = stats.growth.last().map(|g| g.added_bytes).unwrap_or(0);

    page = page.child(
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(12.0))
            .child(stat_card(
                "Total storage",
                format_bytes(stats.summary.logical_bytes),
                format!("+{} added today", format_bytes(added_today)),
            ))
            .child(stat_card(
                "Active files",
                format!("{}", stats.summary.active_files),
                format!("{} folders", stats.summary.active_folders),
            ))
            .child(stat_card(
                "Trash",
                format_bytes(stats.summary.trash_bytes),
                format!("{} trashed files", stats.summary.trashed_files),
            ))
            .child(stat_card(
                "Channels",
                format!("{}", stats.channels.len()),
                format!("{selected_ch} selected"),
            ))
            .child(stat_card(
                "Reclaimable",
                format_bytes(stats.cleanup.total_reclaimable_bytes),
                format!("{} stale uploads", stats.cleanup.stale_uploads),
            )),
    );

    let visible_points: Vec<_> = {
        let len = stats.growth.len();
        let take = app.storage_range_days.min(len);
        stats.growth[len.saturating_sub(take)..].to_vec()
    };
    let max_added = visible_points
        .iter()
        .map(|g| g.added_bytes)
        .max()
        .unwrap_or(1)
        .max(1) as f32;
    let active_idx = app
        .storage_hovered_day
        .filter(|&i| i < visible_points.len())
        .unwrap_or_else(|| visible_points.len().saturating_sub(1));
    let selected_pt = visible_points.get(active_idx);

    let line_values: Vec<f32> = visible_points
        .iter()
        .map(|p| (p.added_bytes as f32 / max_added).clamp(0.0, 1.0))
        .collect();
    let accent_color = c.accent;
    let border_color = c.border;

    let chart_canvas = canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window, _| {
            let left = bounds.left() + px(8.0);
            let right = bounds.right() - px(8.0);
            let top = bounds.top() + px(12.0);
            let bottom = bounds.bottom() - px(12.0);
            let w = (right - left).max(px(1.0));
            let h = (bottom - top).max(px(1.0));

            for step in 0..=4 {
                let y = top + h * (step as f32 / 4.0);
                let mut grid = PathBuilder::stroke(px(1.0));
                grid.move_to(point(left, y));
                grid.line_to(point(right, y));
                if let Ok(path) = grid.build() {
                    window.paint_path(path, border_color);
                }
            }

            if line_values.len() >= 2 {
                let denom = (line_values.len() - 1) as f32;
                let mut stroke = PathBuilder::stroke(px(2.5));
                for (i, val) in line_values.iter().enumerate() {
                    let x = left + w * (i as f32 / denom);
                    let y = bottom - h * *val;
                    if i == 0 {
                        stroke.move_to(point(x, y));
                    } else {
                        stroke.line_to(point(x, y));
                    }
                }
                if let Ok(path) = stroke.build() {
                    window.paint_path(path, accent_color);
                }
                // Paint subtle data-point markers
                for (i, val) in line_values.iter().enumerate() {
                    let x = left + w * (i as f32 / denom);
                    let y = bottom - h * *val;
                    let r = if i == active_idx { px(4.5) } else { px(2.5) };
                    let mut dot = PathBuilder::stroke(r * 2.0);
                    dot.move_to(point(x - px(0.25), y));
                    dot.line_to(point(x + px(0.25), y));
                    if let Ok(path) = dot.build() {
                        window.paint_path(path, accent_color);
                    }
                }
            }
        },
    )
    .w_full()
    .h(px(180.0));

    let mut y_axis = div()
        .w(px(64.0))
        .h(px(180.0))
        .flex()
        .flex_col()
        .justify_between()
        .items_end()
        .pr(px(8.0))
        .py(px(6.0));
    for ratio in [1.0_f32, 0.75, 0.5, 0.25, 0.0] {
        y_axis = y_axis.child(
            div()
                .text_size(px(11.0))
                .text_color(c.muted)
                .child(format_bytes((max_added * ratio) as i64)),
        );
    }

    // Only 3 non-overlapping X-axis labels (first, middle, last) matching web UI
    let mut x_axis = div()
        .flex()
        .flex_row()
        .justify_between()
        .pl(px(72.0))
        .pr(px(8.0))
        .pt(px(6.0));
    let label_indices: Vec<usize> = match visible_points.len() {
        0 => vec![],
        1 => vec![0],
        2 => vec![0, 1],
        n => vec![0, n / 2, n - 1],
    };
    for idx in label_indices {
        if let Some(pt) = visible_points.get(idx) {
            let is_selected = idx == active_idx;
            x_axis = x_axis.child(
                div()
                    .id(SharedString::from(format!("growth-day-{idx}")))
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(6.0))
                    .text_size(px(11.0))
                    .text_color(if is_selected { c.accent } else { c.muted })
                    .cursor_pointer()
                    .on_click({
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                this.storage_hovered_day = Some(idx);
                                cx.notify();
                            });
                        }
                    })
                    .child(pt.day.format("%b %d").to_string()),
            );
        }
    }

    let mut range_group = div().flex().flex_row().gap(px(4.0));
    for range in [7usize, 30, 60, 90] {
        let active = app.storage_range_days == range;
        range_group = range_group.child(
            Button::new(SharedString::from(format!("range-{range}")))
                .label(format!("{range}d"))
                .variant(if active {
                    heroui_components::ButtonVariant::Primary
                } else {
                    heroui_components::ButtonVariant::Tertiary
                })
                .with_size(HeroSize::Sm)
                .on_click({
                    let entity = entity.clone();
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            this.storage_range_days = range;
                            this.storage_hovered_day = None;
                            cx.notify();
                        });
                    }
                }),
        );
    }

    let growth_card = Card::new()
        .p(px(20.0))
        .gap(px(14.0))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_start()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(16.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(c.foreground)
                                .child("Storage growth"),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(c.muted)
                                .child("Daily bytes added across your Telegram storage channels."),
                        ),
                )
                .child(range_group),
        )
        .when_some(selected_pt, |card, pt| {
            card.child(
                div()
                    .flex()
                    .flex_row()
                    .items_baseline()
                    .justify_between()
                    .text_size(px(13.0))
                    .child(
                        div()
                            .text_color(c.muted)
                            .child(pt.day.format("%B %d, %Y").to_string()),
                    )
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(c.foreground)
                            .child(format!("+{} added", format_bytes(pt.added_bytes))),
                    ),
            )
        })
        .child(
            div()
                .p(px(12.0))
                .rounded(px(12.0))
                .bg(c.surface_secondary)
                .border_1()
                .border_color(c.border)
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_stretch()
                        .child(y_axis)
                        .child(div().flex_1().child(chart_canvas)),
                )
                .child(x_axis),
        );

    page = page.child(growth_card);

    let stack_cols = vw < 900.0;
    let total_bytes = stats.summary.logical_bytes.max(1) as f32;
    let mut cat_card = Card::new()
        .flex_1()
        .p(px(20.0))
        .gap(px(16.0))
        .child(
            CardHeader::new()
                .child(CardTitle::new("Storage composition"))
                .child(CardDescription::new("Space used by file category.")),
        );

    for (idx, cat) in stats.categories.iter().enumerate() {
        let pct = ((cat.total_size as f32 / total_bytes) * 100.0).clamp(0.0, 100.0);
        cat_card = cat_card.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_between()
                        .text_size(px(13.0))
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(c.foreground)
                                .child(category_label(cat.category)),
                        )
                        .child(div().text_color(c.muted).child(format!(
                            "{} · {} files",
                            format_bytes(cat.total_size),
                            cat.total_files
                        ))),
                )
                .child(
                    ProgressBar::new(SharedString::from(format!("cat-bar-{idx}")), pct)
                        .show_value(false),
                ),
        );
    }

    let total_parts: i64 = stats
        .channels
        .iter()
        .map(|ch| ch.part_count)
        .sum::<i64>()
        .max(1);
    let mut ch_list = div()
        .rounded(px(12.0))
        .border_1()
        .border_color(c.border)
        .flex()
        .flex_col();
    for (idx, ch) in stats.channels.iter().enumerate() {
        let pct = ((ch.part_count as f32 / total_parts as f32) * 100.0).clamp(0.0, 100.0);
        let is_last = idx + 1 == stats.channels.len();
        ch_list = ch_list.child(
            div()
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .when(!is_last, |d| d.border_b_1().border_color(c.border))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(c.foreground)
                                .child(ch.name.clone()),
                        )
                        .when(ch.selected, |d| {
                            d.child(Chip::new("Selected").soft().accent().with_size(HeroSize::Sm))
                        }),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(c.muted)
                        .child(format!("{} parts ({pct:.1}%)", ch.part_count)),
                )
                .child(
                    ProgressBar::new(SharedString::from(format!("ch-bar-{idx}")), pct)
                        .show_value(false),
                ),
        );
    }

    let dist_card = Card::new()
        .flex_1()
        .p(px(20.0))
        .gap(px(16.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_start()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(16.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(c.foreground)
                                .child("Channel distribution"),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(c.muted)
                                .child("Stored file parts across configured Telegram channels."),
                        ),
                )
                .child(
                    Button::new("btn-manage-channels")
                        .label("Manage")
                        .tertiary()
                        .with_size(HeroSize::Sm)
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    this.navigate(
                                        TeldriveRoute::Settings(SettingsTab::Channels),
                                        false,
                                        cx,
                                    );
                                });
                            }
                        }),
                ),
        )
        .child(ch_list);

    page = page.child(
        div()
            .flex()
            .when(stack_cols, |d| d.flex_col())
            .when(!stack_cols, |d| d.flex_row())
            .gap(px(16.0))
            .child(cat_card)
            .child(dist_card),
    );

    let metric_row = |label: String, value: String, strong: bool, border_b: bool| {
        div()
            .px(px(16.0))
            .py(px(12.0))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .when(border_b, |d| d.border_b_1().border_color(c.border))
            .child(
                div()
                    .text_size(px(13.0))
                    .when(strong, |d| d.font_weight(gpui::FontWeight::SEMIBOLD))
                    .text_color(c.foreground)
                    .child(label),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .when(strong, |d| d.font_weight(gpui::FontWeight::SEMIBOLD))
                    .text_color(c.foreground)
                    .child(value),
            )
    };

    let cleanup_card = Card::new()
        .flex_1()
        .p(px(20.0))
        .gap(px(16.0))
        .child(
            CardHeader::new()
                .child(CardTitle::new("Cleanup opportunities"))
                .child(CardDescription::new(
                    "Space that can be freed from trash and stale uploads.",
                )),
        )
        .child(
            div()
                .rounded(px(12.0))
                .border_1()
                .border_color(c.border)
                .flex()
                .flex_col()
                .child(metric_row(
                    "Trash".to_string(),
                    format_bytes(stats.cleanup.trash_bytes),
                    false,
                    true,
                ))
                .child(metric_row(
                    format!("Stale uploads ({} sessions)", stats.cleanup.stale_uploads),
                    format_bytes(stats.cleanup.stale_upload_bytes),
                    false,
                    true,
                ))
                .child(metric_row(
                    "Total reclaimable".to_string(),
                    format_bytes(stats.cleanup.total_reclaimable_bytes),
                    true,
                    false,
                )),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(c.muted)
                        .child("Nothing is deleted automatically."),
                )
                .child(
                    Button::new("btn-review-trash")
                        .label("Review trash")
                        .primary()
                        .with_size(HeroSize::Sm)
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    this.navigate(TeldriveRoute::Trash, false, cx);
                                });
                            }
                        }),
                ),
        );

    let mut activity_list = div()
        .rounded(px(12.0))
        .border_1()
        .border_color(c.border)
        .flex()
        .flex_col();
    if stats.activity.is_empty() {
        activity_list = activity_list.child(
            div()
                .p(px(24.0))
                .text_size(px(13.0))
                .text_color(c.muted)
                .child("No recent storage activity."),
        );
    } else {
        for (idx, act) in stats.activity.iter().enumerate() {
            let is_last = idx + 1 == stats.activity.len();
            activity_list = activity_list.child(
                div()
                    .px(px(16.0))
                    .py(px(12.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .when(!is_last, |d| d.border_b_1().border_color(c.border))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(c.foreground)
                                    .child(format_activity_type(&act.type_)),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(c.muted)
                                    .child(act.label.clone()),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(c.muted)
                            .child(format_date(&act.occurred_at)),
                    ),
            );
        }
    }

    let activity_card = Card::new()
        .flex_1()
        .p(px(20.0))
        .gap(px(16.0))
        .child(
            CardHeader::new()
                .child(CardTitle::new("Recent activity"))
                .child(CardDescription::new("Latest file and channel events.")),
        )
        .child(activity_list);

    page = page.child(
        div()
            .flex()
            .when(stack_cols, |d| d.flex_col())
            .when(!stack_cols, |d| d.flex_row())
            .gap(px(16.0))
            .child(cleanup_card)
            .child(activity_card),
    );

    page.into_any_element()
}


