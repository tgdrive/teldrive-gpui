//! Pixel-accurate HeroUI-GPUI port of Teldrive Web UI Settings
//! (`_settings.tsx` + all 11 `_settings.settings.*.tsx` tabs + Desktop Server URL & API Key connection).

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement as _, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_base::{Scrollbar, ScrollbarMode};
use heroui_components::{
    ActiveHeroTheme as _, Alert, Button, ButtonVariant, Card, CardContent, CardDescription,
    CardHeader, CardTitle, Chip, Disableable as _, HeroColor, HeroSize, Input, NumberField,
    Select, Separator, Sizable as _, Spinner, Switch,
};
use std::str::FromStr;
use teldrive_api::types::{ApiKeyCreateRequest, ApiKeyCreateRequestName, UserRole};

use crate::{
    TeldriveApp, ThemeChoice,
    assets::{icon_svg, icons},
    format::{format_bytes, format_date},
    queries,
    router::{SettingsTab, TeldriveRoute},
    theme,
};

fn settings_tab_icon(tab: SettingsTab) -> &'static str {
    match tab {
        SettingsTab::Overview => icons::PERSON,
        SettingsTab::Users => icons::PERSON,
        SettingsTab::Channels => icons::DATABASE,
        SettingsTab::Bots => icons::LAYERS,
        SettingsTab::Sessions => icons::LIST_UL,
        SettingsTab::ApiKeys => icons::KEY,
        SettingsTab::Uploads => icons::ARROW_UP_FROM_LINE,
        SettingsTab::Appearance => icons::PALETTE,
        SettingsTab::Reader => icons::BOOK_OPEN,
        SettingsTab::Player => icons::PLAY,
        SettingsTab::PeriodicJobs => icons::CLOCK,
    }
}

/// Exact port of `SettingsPageHeader` from `teldrive/ui/src/components/settings-layout.tsx`.
fn settings_page_header(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    actions: Vec<AnyElement>,
    cx: &Context<TeldriveApp>,
) -> AnyElement {
    let c = cx.hero_theme().colors;
    div()
        .w_full()
        .pb(px(20.0))
        .border_b_1()
        .border_color(c.border)
        .flex()
        .flex_row()
        .items_start()
        .justify_between()
        .gap(px(16.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(20.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c.foreground)
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_size(px(14.0))
                        .text_color(c.muted)
                        .child(description.into()),
                ),
        )
        .when(!actions.is_empty(), |d| {
            d.child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .children(actions),
            )
        })
        .into_any_element()
}

/// Exact port of `SettingsSection` from `teldrive/ui/src/components/settings-layout.tsx`.
fn settings_section(
    title: impl Into<SharedString>,
    description: Option<&str>,
    actions: Vec<AnyElement>,
    rows: Vec<AnyElement>,
    cx: &Context<TeldriveApp>,
) -> AnyElement {
    let c = cx.hero_theme().colors;
    let has_actions = !actions.is_empty();
    let title_str: SharedString = title.into();
    let desc_owned = description.map(|s| SharedString::from(s.to_string()));

    Card::new()
        .w_full()
        .p(px(0.0))
        .gap(px(0.0))
        .overflow_hidden()
        .border_1()
        .border_color(c.border)
        .bg(c.surface)
        .shadow_none()
        .child(
            CardHeader::new()
                .px(px(20.0))
                .py(px(16.0))
                .border_b_1()
                .border_color(c.border)
                .child(if has_actions {
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_start()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    CardTitle::new(title_str)
                                        .text_size(px(14.0))
                                        .font_weight(FontWeight::SEMIBOLD),
                                )
                                .when_some(desc_owned, |d, desc| {
                                    d.child(CardDescription::new(desc).text_size(px(12.0)))
                                }),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .children(actions),
                        )
                        .into_any_element()
                } else {
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            CardTitle::new(title_str)
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .when_some(desc_owned, |d, desc| {
                            d.child(CardDescription::new(desc).text_size(px(12.0)))
                        })
                        .into_any_element()
                }),
        )
        .child(
            CardContent::new()
                .p(px(0.0))
                .flex()
                .flex_col()
                .children(rows),
        )
        .into_any_element()
}

/// Exact port of `SettingsRow` from `teldrive/ui/src/components/settings-layout.tsx`.
fn settings_row(
    label: impl Into<SharedString>,
    description: Option<SharedString>,
    control: AnyElement,
    is_last: bool,
    cx: &Context<TeldriveApp>,
) -> AnyElement {
    let c = cx.hero_theme().colors;
    div()
        .w_full()
        .px(px(20.0))
        .py(px(16.0))
        .when(!is_last, |d| d.border_b_1().border_color(c.border))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c.foreground)
                        .child(label.into()),
                )
                .when_some(description, |d, desc| {
                    d.child(
                        div()
                            .text_size(px(12.0))
                            .text_color(c.muted)
                            .child(desc),
                    )
                }),
        )
        .child(
            div()
                .w(px(320.0))
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .child(control),
        )
        .into_any_element()
}

/// Outer 2-column Settings layout matching `teldrive/ui/src/routes/_settings.tsx`.
pub fn render_settings(
    app: &mut TeldriveApp,
    active_tab: SettingsTab,
    window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let hero_theme = cx.hero_theme();
    let c = hero_theme.colors;
    let accent_soft_bg = theme::accent_tint_10(c.accent);
    let default_hover_bg = theme::default_hover_tint(c.default);
    let entity = cx.entity();

    let groups: [(&str, &[SettingsTab]); 5] = [
        ("ACCOUNT", &[SettingsTab::Overview, SettingsTab::Users]),
        ("STORAGE", &[SettingsTab::Channels, SettingsTab::Bots]),
        ("SECURITY", &[SettingsTab::Sessions, SettingsTab::ApiKeys]),
        (
            "PREFERENCES",
            &[
                SettingsTab::Uploads,
                SettingsTab::Appearance,
                SettingsTab::Reader,
                SettingsTab::Player,
            ],
        ),
        ("SYSTEM", &[SettingsTab::PeriodicJobs]),
    ];

    let mut sub_nav = div()
        .w_full()
        .flex_shrink_0()
        .pb(px(24.0))
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(
            div()
                .px(px(8.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(18.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c.foreground)
                        .child("Settings"),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(c.muted)
                        .child("Manage your account, storage, security, and preferences."),
                ),
        );

    for (group_idx, (group_name, tabs)) in groups.iter().enumerate() {
        let mut group_col = div().flex().flex_col().gap(px(4.0));
        if group_idx > 0 {
            group_col = group_col.child(div().mb(px(8.0)).child(Separator::horizontal()));
        }
        group_col = group_col.child(
            div()
                .px(px(8.0))
                .pb(px(4.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c.muted)
                .child(*group_name),
        );

        for &tab in *tabs {
            let is_active = tab == active_tab;
            let icon_color = if is_active { c.accent } else { c.muted };
            let fg = c.foreground;
            group_col = group_col.child(
                div()
                    .id(SharedString::from(format!("set-nav-{}", tab.slug())))
                    .min_h(px(40.0))
                    .w_full()
                    .rounded(px(8.0))
                    .px(px(12.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.0))
                    .text_size(px(14.0))
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .when(is_active, |d| d.bg(accent_soft_bg).text_color(c.accent))
                    .when(!is_active, |d| {
                        d.text_color(c.muted)
                            .hover(move |s| s.bg(default_hover_bg).text_color(fg))
                    })
                    .on_click({
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                this.main_outlet_scroll
                                    .set_offset(gpui::point(px(0.0), px(0.0)));
                                this.navigate(TeldriveRoute::Settings(tab), false, cx);
                            });
                        }
                    })
                    .child(icon_svg(settings_tab_icon(tab), 16.0, icon_color))
                    .child(tab.label()),
            );
        }

        sub_nav = sub_nav.child(group_col);
    }

    let detail = render_settings_tab_body(app, active_tab, window, cx);
    let vw: f32 = window.viewport_size().width.into();
    let is_wide = vw >= 900.0;

    if is_wide {
        div()
            .w_full()
            .flex_1()
            .min_h_0()
            .max_w(px(1280.0))
            .mx_auto()
            .flex()
            .flex_row()
            .gap(px(24.0))
            .child(
                div()
                    .id("settings-sidebar-scroll")
                    .w(px(240.0))
                    .flex_shrink_0()
                    .h_full()
                    .min_h_0()
                    .overflow_y_scroll()
                    .border_r_1()
                    .border_color(c.border)
                    .pr(px(20.0))
                    .child(sub_nav),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .h_full()
                    .child(
                        div()
                            .id("settings-content-scroll")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&app.main_outlet_scroll)
                            .pr(px(14.0))
                            .pb(px(120.0))
                            .child(div().w_full().flex_shrink_0().child(detail)),
                    )
                    .child(
                        Scrollbar::vertical(&app.main_outlet_scroll)
                            .mode(ScrollbarMode::Always),
                    ),
            )
            .into_any_element()
    } else {
        let mut pill_bar = div()
            .w_full()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(6.0))
            .pb(px(12.0))
            .border_b_1()
            .border_color(c.border);
        for &(_, tabs) in &groups {
            for &tab in tabs {
                let is_active = tab == active_tab;
                let icon_color = if is_active { c.accent } else { c.muted };
                let fg = c.foreground;
                pill_bar = pill_bar.child(
                    div()
                        .id(SharedString::from(format!("set-pill-{}", tab.slug())))
                        .h(px(34.0))
                        .px(px(12.0))
                        .rounded_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .cursor_pointer()
                        .when(is_active, |d| d.bg(accent_soft_bg).text_color(c.accent))
                        .when(!is_active, |d| {
                            d.bg(c.surface)
                                .border_1()
                                .border_color(c.border)
                                .text_color(c.muted)
                                .hover(move |s| s.bg(default_hover_bg).text_color(fg))
                        })
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    this.main_outlet_scroll
                                        .set_offset(gpui::point(px(0.0), px(0.0)));
                                    this.navigate(TeldriveRoute::Settings(tab), false, cx);
                                });
                            }
                        })
                        .child(icon_svg(settings_tab_icon(tab), 14.0, icon_color))
                        .child(tab.label()),
                );
            }
        }
        div()
            .w_full()
            .flex_1()
            .min_h_0()
            .max_w(px(1280.0))
            .mx_auto()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(pill_bar.flex_shrink_0())
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .w_full()
                    .child(
                        div()
                            .id("settings-content-scroll")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&app.main_outlet_scroll)
                            .pr(px(14.0))
                            .pb(px(120.0))
                            .child(div().w_full().flex_shrink_0().child(detail)),
                    )
                    .child(
                        Scrollbar::vertical(&app.main_outlet_scroll)
                            .mode(ScrollbarMode::Always),
                    ),
            )
            .into_any_element()
    }
}

fn render_settings_tab_body(
    app: &mut TeldriveApp,
    tab: SettingsTab,
    window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    match tab {
        SettingsTab::Overview => render_overview(app, cx),
        SettingsTab::Users => render_users(app, cx),
        SettingsTab::Channels => render_channels(app, window, cx),
        SettingsTab::Bots => render_bots(app, window, cx),
        SettingsTab::Sessions => render_sessions(app, cx),
        SettingsTab::ApiKeys => render_api_keys(app, window, cx),
        SettingsTab::Uploads => render_uploads(app, cx),
        SettingsTab::Appearance => render_appearance(app, cx),
        SettingsTab::Reader => render_reader(app, cx),
        SettingsTab::Player => render_player(app, cx),
        SettingsTab::PeriodicJobs => render_periodic_jobs(app, window, cx),
    }
}

fn render_overview(app: &mut TeldriveApp, cx: &mut Context<TeldriveApp>) -> AnyElement {
    let c = cx.hero_theme().colors;
    let api = app.api.clone();
    let entity = cx.entity();

    let me = app
        .query_client
        .update(cx, |qc, cx| queries::ensure_me(qc, api.clone(), cx));
    let storage = app
        .query_client
        .update(cx, |qc, cx| queries::ensure_storage_stats(qc, api, cx));

    let (display_name, handle_desc, role_label, role_color, created_str) =
        if let Some(u) = &me.data {
            let name = u
                .display_name
                .clone()
                .filter(|s| !s.is_empty())
                .or_else(|| u.username.clone())
                .unwrap_or_else(|| format!("User #{}", u.user_id));
            let desc = u
                .username
                .as_ref()
                .map(|un| format!("@{un}"))
                .unwrap_or_else(|| format!("Telegram User #{}", u.user_id));
            let (r_lbl, r_col) = match u.role {
                UserRole::Owner => ("Owner", HeroColor::Accent),
                UserRole::Admin => ("Admin", HeroColor::Warning),
                UserRole::User => ("User", HeroColor::Default),
            };
            (name, desc, r_lbl, r_col, format_date(&u.created_at))
        } else {
            (
                "Not signed in".to_string(),
                "Connect to a Teldrive server or use Demo Workspace".to_string(),
                "Guest",
                HeroColor::Default,
                "—".to_string(),
            )
        };

    let (total_files, total_bytes, open_uploads) = if let Some(s) = &storage.data {
        (
            format!("{}", s.summary.active_files),
            format_bytes(s.summary.logical_bytes),
            "0".to_string(),
        )
    } else {
        ("0".to_string(), "0 B".to_string(), "0".to_string())
    };

    let connection_rows = vec![
        settings_row(
            "Server URL",
            Some("URL of your self-hosted Teldrive instance (e.g. https://teldrive.example.com — /api is added automatically).".into()),
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            Input::new(&app.server_url_input)
                                .secondary()
                                .prefix(icon_svg(icons::LINK, 14.0, c.muted)),
                        ),
                )
                .child(
                    Button::new("settings-connect-server")
                        .label(if app.connecting { "Connecting…" } else { "Save" })
                        .primary()
                        .with_size(HeroSize::Sm)
                        .disabled(app.connecting)
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    this.connect_server(false, cx);
                                });
                            }
                        }),
                )
                .into_any_element(),
            true,
            cx,
        ),
    ];

    let profile_rows = vec![
        settings_row(
            display_name,
            Some(handle_desc.into()),
            Chip::new(role_label)
                .soft()
                .color(role_color)
                .with_size(HeroSize::Sm)
                .into_any_element(),
            false,
            cx,
        ),
        settings_row(
            "Created",
            Some("Date your Teldrive account was initialized.".into()),
            div()
                .text_size(px(14.0))
                .text_color(c.muted)
                .child(created_str)
                .into_any_element(),
            true,
            cx,
        ),
    ];

    let stats_rows = vec![
        settings_row(
            "Files",
            None,
            div()
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c.foreground)
                .child(total_files)
                .into_any_element(),
            false,
            cx,
        ),
        settings_row(
            "Stored",
            None,
            div()
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c.foreground)
                .child(total_bytes)
                .into_any_element(),
            false,
            cx,
        ),
        settings_row(
            "Open uploads",
            None,
            div()
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c.foreground)
                .child(open_uploads)
                .into_any_element(),
            true,
            cx,
        ),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(24.0))
        .child(settings_page_header(
            "Account",
            "Manage your Teldrive profile, desktop server connection, and drive summary.",
            vec![Button::new("settings-logout")
                .label("Log out")
                .danger()
                .with_size(HeroSize::Sm)
                .on_click({
                    let entity = entity.clone();
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            this.logout(cx);
                        });
                    }
                })
                .into_any_element()],
            cx,
        ))
        .child(settings_section(
            "Desktop Server Connection",
            Some("Connect this desktop app directly to any self-hosted Teldrive server URL with an optional API key."),
            vec![],
            connection_rows,
            cx,
        ))
        .child(settings_section(
            "Profile",
            Some("Your Telegram identity and workspace role."),
            vec![],
            profile_rows,
            cx,
        ))
        .child(settings_section(
            "Drive statistics",
            Some("Summary of files and storage across your Telegram channels."),
            vec![],
            stats_rows,
            cx,
        ))
        .into_any_element()
}

fn render_users(app: &mut TeldriveApp, cx: &mut Context<TeldriveApp>) -> AnyElement {
    let c = cx.hero_theme().colors;
    let entity = cx.entity();
    let api = app.api.clone();
    let snap = app
        .query_client
        .update(cx, |qc, cx| queries::ensure_admin_users(qc, api, cx));
    let filter = app
        .settings_users_search
        .read(cx)
        .value()
        .trim()
        .to_lowercase();

    let mut rows = Vec::new();
    rows.push(
        div()
            .w_full()
            .px(px(20.0))
            .py(px(14.0))
            .border_b_1()
            .border_color(c.border)
            .child(
                div().max_w(px(420.0)).child(
                    Input::new(&app.settings_users_search)
                        .secondary()
                        .prefix(icon_svg(icons::MAGNIFIER, 14.0, c.muted)),
                ),
            )
            .into_any_element(),
    );

    if let Some(err) = &snap.error {
        if snap.data.is_none() {
            rows.push(
                div()
                    .p(px(16.0))
                    .child(
                        Alert::new()
                            .danger()
                            .title("Unable to load users")
                            .description(err.message.clone()),
                    )
                    .into_any_element(),
            );
        }
    } else if let Some(resp) = &snap.data {
        let matching: Vec<_> = resp
            .iter()
            .filter(|u| {
                if filter.is_empty() {
                    return true;
                }
                let uname = u.username.as_deref().unwrap_or_default().to_lowercase();
                let name = u.display_name.as_deref().unwrap_or_default().to_lowercase();
                uname.contains(&filter)
                    || name.contains(&filter)
                    || u.user_id.to_string().contains(&filter)
            })
            .cloned()
            .collect();

        if matching.is_empty() {
            rows.push(
                div()
                    .px(px(20.0))
                    .py(px(24.0))
                    .text_size(px(14.0))
                    .text_color(c.muted)
                    .child("No matching users found.")
                    .into_any_element(),
            );
        } else {
            let len = matching.len();
            for (pos, user) in matching.into_iter().enumerate() {
                let is_owner = user.role == UserRole::Owner;
                let is_admin = user.role == UserRole::Admin;
                let role_label = match user.role {
                    UserRole::Owner => "owner",
                    UserRole::Admin => "admin",
                    UserRole::User => "user",
                };
                let role_color = if is_owner {
                    HeroColor::Accent
                } else if is_admin {
                    HeroColor::Warning
                } else {
                    HeroColor::Default
                };
                let display_name = user
                    .display_name
                    .clone()
                    .or_else(|| user.username.clone())
                    .unwrap_or_else(|| format!("User {}", user.user_id));
                let username = user.username.clone().unwrap_or_else(|| "unknown".to_string());
                let uid = user.user_id;
                let is_disabled = user.disabled;

                let mut controls = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap(px(6.0))
                    .child(
                        Chip::new(role_label)
                            .soft()
                            .color(role_color)
                            .with_size(HeroSize::Sm),
                    );

                if is_disabled {
                    controls = controls.child(
                        Chip::new("Disabled")
                            .soft()
                            .color(HeroColor::Danger)
                            .with_size(HeroSize::Sm),
                    );
                }

                if !is_owner {
                    let next_role = if is_admin {
                        UserRole::User
                    } else {
                        UserRole::Admin
                    };
                    let dname1 = display_name.clone();
                    let dname2 = display_name.clone();
                    controls = controls
                        .child(
                            Button::new(SharedString::from(format!("user-role-{uid}")))
                                .label(if is_admin { "Make user" } else { "Make admin" })
                                .secondary()
                                .with_size(HeroSize::Sm)
                                .on_click({
                                    let entity = entity.clone();
                                    move |_, _, cx| {
                                        entity.update(cx, |this, cx| {
                                            let api = this.api.clone();
                                            this.query_client.update(cx, |qc, cx| {
                                                queries::mutate_update_admin_user(
                                                    qc,
                                                    api,
                                                    uid,
                                                    Some(next_role),
                                                    None,
                                                    cx,
                                                );
                                            });
                                            this.set_toast(
                                                format!("Updating role for {dname1}…"),
                                                cx,
                                            );
                                        });
                                    }
                                }),
                        )
                        .child(
                            Button::new(SharedString::from(format!("user-disable-{uid}")))
                                .label(if is_disabled { "Enable" } else { "Disable" })
                                .variant(if is_disabled {
                                    ButtonVariant::Secondary
                                } else {
                                    ButtonVariant::Danger
                                })
                                .with_size(HeroSize::Sm)
                                .on_click({
                                    let entity = entity.clone();
                                    move |_, _, cx| {
                                        entity.update(cx, |this, cx| {
                                            let api = this.api.clone();
                                            this.query_client.update(cx, |qc, cx| {
                                                queries::mutate_update_admin_user(
                                                    qc,
                                                    api,
                                                    uid,
                                                    None,
                                                    Some(!is_disabled),
                                                    cx,
                                                );
                                            });
                                            let verb = if is_disabled {
                                                "Enabling"
                                            } else {
                                                "Disabling"
                                            };
                                            this.set_toast(format!("{verb} {dname2}…"), cx);
                                        });
                                    }
                                }),
                        );
                }

                rows.push(settings_row(
                    display_name,
                    Some(format!("@{username} · Telegram ID {uid}").into()),
                    controls.into_any_element(),
                    pos + 1 == len,
                    cx,
                ));
            }
        }
    } else {
        rows.push(
            div()
                .w_full()
                .py(px(40.0))
                .flex()
                .items_center()
                .justify_center()
                .child(Spinner::new().lg())
                .into_any_element(),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap(px(24.0))
        .child(settings_page_header(
            "Users",
            "Manage workspace accounts, admin privileges, and active access.",
            vec![Button::new("users-refresh")
                .label("Refresh")
                .secondary()
                .with_size(HeroSize::Sm)
                .on_click({
                    let entity = entity.clone();
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            this.query_client.update(cx, |qc, cx| {
                                qc.invalidate_prefix(&["admin-users"], cx);
                            });
                            this.set_toast("Refreshing workspace users…", cx);
                        });
                    }
                })
                .into_any_element()],
            cx,
        ))
        .child(settings_section(
            "Workspace users",
            Some("Search by username, display name, or Telegram user ID."),
            vec![],
            rows,
            cx,
        ))
        .into_any_element()
}

fn render_channels(
    app: &mut TeldriveApp,
    window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let c = cx.hero_theme().colors;
    let api = app.api.clone();
    let entity = cx.entity();
    let snap = app
        .query_client
        .update(cx, |qc, cx| queries::ensure_channels(qc, api, cx));

    let create_rows = vec![settings_row(
        "Channel name",
        Some("Creates a private Telegram channel and registers it for storage.".into()),
        div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(div().flex_1().child(Input::new(&app.settings_channel_name).secondary()))
            .child(
                Button::new("channel-create-btn")
                    .label("Create")
                    .primary()
                    .with_size(HeroSize::Sm)
                    .on_click({
                        let entity = entity.clone();
                        move |_, window, cx| {
                            entity.update(cx, |this, cx| {
                                let name =
                                    this.settings_channel_name.read(cx).value().trim().to_string();
                                if name.is_empty() {
                                    this.set_toast("Enter a channel name first", cx);
                                    return;
                                }
                                let api = this.api.clone();
                                this.query_client.update(cx, |qc, cx| {
                                    queries::mutate_create_channel(
                                        qc,
                                        api,
                                        Some(name.clone()),
                                        cx,
                                    );
                                });
                                this.settings_channel_name.update(cx, |i, cx| {
                                    i.set_value("", window, cx);
                                });
                                this.set_toast(format!("Creating channel \"{name}\"…"), cx);
                            });
                        }
                    }),
            )
            .into_any_element(),
        true,
        cx,
    )];

    let mut list_rows = Vec::new();
    if let Some(err) = &snap.error {
        if snap.data.is_none() {
            list_rows.push(
                div()
                    .p(px(16.0))
                    .child(
                        Alert::new()
                            .danger()
                            .title("Unable to load channels")
                            .description(err.message.clone()),
                    )
                    .into_any_element(),
            );
        }
    } else if let Some(resp) = &snap.data {
        if resp.items.is_empty() {
            list_rows.push(
                div()
                    .px(px(20.0))
                    .py(px(28.0))
                    .text_size(px(14.0))
                    .text_color(c.muted)
                    .child("No channels configured yet.")
                    .into_any_element(),
            );
        } else {
            let len = resp.items.len();
            for (idx, ch) in resp.items.iter().enumerate() {
                let ch_name = ch.name.clone();
                let ch_id = ch.id;
                let right = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(if ch.selected {
                        Chip::new("Selected")
                            .soft()
                            .color(HeroColor::Success)
                            .with_size(HeroSize::Sm)
                            .into_any_element()
                    } else {
                        Button::new(SharedString::from(format!("ch-use-{ch_id}")))
                            .label("Use")
                            .secondary()
                            .with_size(HeroSize::Sm)
                            .on_click({
                                let entity = entity.clone();
                                let ch_name = ch_name.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        let api = this.api.clone();
                                        this.query_client.update(cx, |qc, cx| {
                                            queries::mutate_select_channel(qc, api, ch_id, cx);
                                        });
                                        this.set_toast(
                                            format!("Selecting default channel \"{ch_name}\"…"),
                                            cx,
                                        );
                                    });
                                }
                            })
                            .into_any_element()
                    })
                    .child(
                        div()
                            .id(SharedString::from(format!("ch-del-{ch_id}")))
                            .size(px(30.0))
                            .rounded(px(8.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(c.surface_secondary))
                            .on_click({
                                let entity = entity.clone();
                                let ch_name = ch_name.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        let api = this.api.clone();
                                        this.query_client.update(cx, |qc, cx| {
                                            queries::mutate_delete_channel(qc, api, ch_id, cx);
                                        });
                                        this.set_toast(
                                            format!("Removing channel \"{ch_name}\"…"),
                                            cx,
                                        );
                                    });
                                }
                            })
                            .child(icon_svg(icons::TRASH_BIN, 15.0, c.muted)),
                    )
                    .into_any_element();

                list_rows.push(settings_row(
                    ch.name.clone(),
                    Some(format!("Channel ID: {}", ch.id).into()),
                    right,
                    idx + 1 == len,
                    cx,
                ));
            }
        }
    } else {
        list_rows.push(
            div()
                .w_full()
                .py(px(40.0))
                .flex()
                .items_center()
                .justify_center()
                .child(Spinner::new().lg())
                .into_any_element(),
        );
    }

    let _ = window;
    div()
        .flex()
        .flex_col()
        .gap(px(24.0))
        .child(settings_page_header(
            "Channels",
            "Configure Telegram storage channels used for file uploads and backups.",
            vec![Button::new("channels-discover")
                .label("Discover channels")
                .secondary()
                .with_size(HeroSize::Sm)
                .on_click({
                    let entity = entity.clone();
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            let api = this.api.clone();
                            let weak = cx.entity().downgrade();
                            this.set_toast("Scanning Telegram account for channels…", cx);
                            cx.spawn(async move |_, cx| {
                                let res = gpui_tanstack::tokio_runtime()
                                    .spawn(async move {
                                        api.call_with_refresh(|client| async move {
                                            client.discover_channels().await
                                        })
                                        .await
                                        .map(|v| v.len())
                                    })
                                .await;
                                let _ = cx.update(|cx| {
                                    if let Some(ent) = weak.upgrade() {
                                        ent.update(cx, |app, cx| match res {
                                            Ok(Ok(count)) => {
                                                app.query_client.update(cx, |qc, cx| {
                                                    qc.invalidate_prefix(&["channels"], cx);
                                                });
                                                app.set_toast(
                                                    format!("Discovered {count} Telegram channels"),
                                                    cx,
                                                );
                                            }
                                            Ok(Err(e)) => {
                                                app.set_toast(
                                                    format!("Discover failed: {}", e.message),
                                                    cx,
                                                );
                                            }
                                            Err(e) => {
                                                app.set_toast(format!("Discover error: {e}"), cx);
                                            }
                                        });
                                    }
                                });
                            })
                            .detach();
                        });
                    }
                })
                .into_any_element()],
            cx,
        ))
        .child(settings_section(
            "Create channel",
            Some("Create a new Telegram channel for Teldrive uploads."),
            vec![],
            create_rows,
            cx,
        ))
        .child(settings_section(
            "Configured channels",
            Some("Choose the default upload channel or remove unused channels."),
            vec![],
            list_rows,
            cx,
        ))
        .into_any_element()
}

fn render_bots(
    app: &mut TeldriveApp,
    _window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let c = cx.hero_theme().colors;
    let api = app.api.clone();
    let entity = cx.entity();
    let snap = app
        .query_client
        .update(cx, |qc, cx| queries::ensure_bots(qc, api, cx));

    let add_rows = vec![settings_row(
        "Bot tokens",
        Some("Paste one or more BotFather tokens (comma or space separated).".into()),
        div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(div().flex_1().child(Input::new(&app.settings_bot_tokens).secondary()))
            .child(
                Button::new("bots-add-btn")
                    .label("Add bots")
                    .primary()
                    .with_size(HeroSize::Sm)
                    .on_click({
                        let entity = entity.clone();
                        move |_, window, cx| {
                            entity.update(cx, |this, cx| {
                                let raw = this.settings_bot_tokens.read(cx).value().to_string();
                                let tokens: Vec<String> = raw
                                    .split(|ch: char| ch.is_whitespace() || ch == ',')
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(ToString::to_string)
                                    .collect();
                                if tokens.is_empty() {
                                    this.set_toast("Paste at least one bot token first", cx);
                                    return;
                                }
                                let count = tokens.len();
                                let api = this.api.clone();
                                this.query_client.update(cx, |qc, cx| {
                                    queries::mutate_create_bots(qc, api, tokens, cx);
                                });
                                this.settings_bot_tokens.update(cx, |i, cx| {
                                    i.set_value("", window, cx);
                                });
                                this.set_toast(format!("Adding {count} worker bot(s)…"), cx);
                            });
                        }
                    }),
            )
            .into_any_element(),
        true,
        cx,
    )];

    let mut list_rows = Vec::new();
    let bot_count = snap.data.as_ref().map(|d| d.items.len()).unwrap_or(0);
    if let Some(err) = &snap.error {
        if snap.data.is_none() {
            list_rows.push(
                div()
                    .p(px(16.0))
                    .child(
                        Alert::new()
                            .danger()
                            .title("Unable to load bots")
                            .description(err.message.clone()),
                    )
                    .into_any_element(),
            );
        }
    } else if let Some(resp) = &snap.data {
        if resp.items.is_empty() {
            list_rows.push(
                div()
                    .px(px(20.0))
                    .py(px(28.0))
                    .text_size(px(14.0))
                    .text_color(c.muted)
                    .child("No worker bots configured yet.")
                    .into_any_element(),
            );
        } else {
            let len = resp.items.len();
            for (idx, bot) in resp.items.iter().enumerate() {
                let bot_label = format!(
                    "@{}",
                    bot.username
                        .clone()
                        .unwrap_or_else(|| format!("bot-{}", bot.id))
                );
                let bot_id = bot.id;
                let right = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        Chip::new(if bot.enabled { "Enabled" } else { "Disabled" })
                            .soft()
                            .color(if bot.enabled {
                                HeroColor::Success
                            } else {
                                HeroColor::Warning
                            })
                            .with_size(HeroSize::Sm),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("bot-del-{bot_id}")))
                            .size(px(30.0))
                            .rounded(px(8.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(c.surface_secondary))
                            .on_click({
                                let entity = entity.clone();
                                let bot_label = bot_label.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        let api = this.api.clone();
                                        this.query_client.update(cx, |qc, cx| {
                                            queries::mutate_delete_bot(qc, api, bot_id, cx);
                                        });
                                        this.set_toast(format!("Removing bot {bot_label}…"), cx);
                                    });
                                }
                            })
                            .child(icon_svg(icons::TRASH_BIN, 15.0, c.muted)),
                    )
                    .into_any_element();

                list_rows.push(settings_row(
                    bot_label,
                    Some(format!("Added {}", format_date(&bot.created_at)).into()),
                    right,
                    idx + 1 == len,
                    cx,
                ));
            }
        }
    } else {
        list_rows.push(
            div()
                .w_full()
                .py(px(40.0))
                .flex()
                .items_center()
                .justify_center()
                .child(Spinner::new().lg())
                .into_any_element(),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap(px(24.0))
        .child(settings_page_header(
            "Bots",
            "Register Telegram worker bots to accelerate parallel downloads and uploads.",
            vec![],
            cx,
        ))
        .child(settings_section(
            "Add bots",
            Some("Add one or more BotFather tokens to expand your worker pool."),
            vec![],
            add_rows,
            cx,
        ))
        .child(settings_section(
            "Configured bots",
            Some("Worker bots connected to your storage channels."),
            vec![Button::new("bots-provision-all")
                .label("Provision all")
                .secondary()
                .with_size(HeroSize::Sm)
                .disabled(bot_count == 0)
                .on_click({
                    let entity = entity.clone();
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            let api = this.api.clone();
                            this.query_client.update(cx, |qc, cx| {
                                queries::mutate_provision_bots(qc, api, cx);
                            });
                            this.set_toast("Provisioning bots across channels…", cx);
                        });
                    }
                })
                .into_any_element()],
            list_rows,
            cx,
        ))
        .into_any_element()
}

fn render_sessions(app: &mut TeldriveApp, cx: &mut Context<TeldriveApp>) -> AnyElement {
    let c = cx.hero_theme().colors;
    let api = app.api.clone();
    let entity = cx.entity();
    let snap = app
        .query_client
        .update(cx, |qc, cx| queries::ensure_sessions(qc, api, cx));

    let mut rows = Vec::new();
    if let Some(err) = &snap.error {
        if snap.data.is_none() {
            rows.push(
                div()
                    .p(px(16.0))
                    .child(
                        Alert::new()
                            .danger()
                            .title("Unable to load sessions")
                            .description(err.message.clone()),
                    )
                    .into_any_element(),
            );
        }
    } else if let Some(resp) = &snap.data {
        if resp.items.is_empty() {
            rows.push(
                div()
                    .px(px(20.0))
                    .py(px(28.0))
                    .text_size(px(14.0))
                    .text_color(c.muted)
                    .child("No active sessions.")
                    .into_any_element(),
            );
        } else {
            let len = resp.items.len();
            for (idx, s) in resp.items.iter().enumerate() {
                let sid = s.id;
                let right = if s.current {
                    Chip::new("Current")
                        .soft()
                        .color(HeroColor::Success)
                        .with_size(HeroSize::Sm)
                        .into_any_element()
                } else {
                    div()
                        .id(SharedString::from(format!("sess-rev-{idx}")))
                        .size(px(30.0))
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|st| st.bg(c.surface_secondary))
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    let api = this.api.clone();
                                    this.query_client.update(cx, |qc, cx| {
                                        queries::mutate_revoke_session(qc, api, sid, cx);
                                    });
                                    this.set_toast("Revoking session…", cx);
                                });
                            }
                        })
                        .child(icon_svg(icons::TRASH_BIN, 15.0, c.muted))
                        .into_any_element()
                };

                rows.push(settings_row(
                    if s.current {
                        "Current session"
                    } else {
                        "Other session"
                    },
                    Some(
                        format!(
                            "Created {} · Expires {}",
                            format_date(&s.created_at),
                            format_date(&s.expires_at)
                        )
                        .into(),
                    ),
                    right,
                    idx + 1 == len,
                    cx,
                ));
            }
        }
    } else {
        rows.push(
            div()
                .w_full()
                .py(px(40.0))
                .flex()
                .items_center()
                .justify_center()
                .child(Spinner::new().lg())
                .into_any_element(),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap(px(24.0))
        .child(settings_page_header(
            "Sessions",
            "Review active sessions signed in to your Teldrive account and revoke unused devices.",
            vec![],
            cx,
        ))
        .child(settings_section(
            "Active sessions",
            Some("Sessions currently authorized to access your library."),
            vec![],
            rows,
            cx,
        ))
        .into_any_element()
}

fn render_api_keys(
    app: &mut TeldriveApp,
    _window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let c = cx.hero_theme().colors;
    let api = app.api.clone();
    let entity = cx.entity();
    let snap = app
        .query_client
        .update(cx, |qc, cx| queries::ensure_api_keys(qc, api, cx));

    let has_secret = app.settings_created_key_secret.is_some();
    let mut create_rows = vec![settings_row(
        "Key name",
        Some("Label this API key so you can identify which desktop app or script uses it.".into()),
        div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(div().flex_1().child(Input::new(&app.settings_api_key_name).secondary()))
            .child(
                Button::new("apikey-create-btn")
                    .label("Create key")
                    .primary()
                    .with_size(HeroSize::Sm)
                    .on_click({
                        let entity = entity.clone();
                        move |_, window, cx| {
                            entity.update(cx, |this, cx| {
                                let name =
                                    this.settings_api_key_name.read(cx).value().trim().to_string();
                                if name.is_empty() {
                                    this.set_toast("Enter a name for the API key", cx);
                                    return;
                                }
                                this.settings_api_key_name.update(cx, |i, cx| {
                                    i.set_value("", window, cx);
                                });
                                if this.demo_mode {
                                    let generated = format!(
                                        "td_demo_{}",
                                        uuid::Uuid::new_v4().simple()
                                    );
                                    this.settings_created_key_secret = Some(generated);
                                    this.set_toast(format!("Created API key \"{name}\""), cx);
                                    return;
                                }
                                let api = this.api.clone();
                                let weak = cx.entity().downgrade();
                                let Ok(parsed_name) = ApiKeyCreateRequestName::from_str(&name) else {
                                    this.set_toast("Invalid API key name", cx);
                                    return;
                                };
                                this.set_toast(format!("Creating API key \"{name}\"…"), cx);
                                cx.spawn(async move |_, cx| {
                                    let res = gpui_tanstack::tokio_runtime()
                                        .spawn(async move {
                                            let idem = uuid::Uuid::new_v4();
                                            let body = ApiKeyCreateRequest {
                                                name: parsed_name,
                                                expires_at: None,
                                            };
                                            api.call_with_refresh(|client| {
                                                let body = body.clone();
                                                async move {
                                                    client.create_api_key(&idem, &body).await
                                                }
                                            })
                                            .await
                                            .map(|r| r.secret)
                                        })
                                    .await;
                                    let _ = cx.update(|cx| {
                                        if let Some(ent) = weak.upgrade() {
                                            ent.update(cx, |app, cx| match res {
                                                Ok(Ok(secret)) => {
                                                    app.settings_created_key_secret = Some(secret);
                                                    app.query_client.update(cx, |qc, cx| {
                                                        qc.invalidate_prefix(&["api-keys"], cx);
                                                    });
                                                    app.set_toast(
                                                        format!("Created API key \"{name}\""),
                                                        cx,
                                                    );
                                                }
                                                Ok(Err(e)) => {
                                                    app.set_toast(
                                                        format!("Create key failed: {}", e.message),
                                                        cx,
                                                    );
                                                }
                                                Err(e) => {
                                                    app.set_toast(
                                                        format!("Create key error: {e}"),
                                                        cx,
                                                    );
                                                }
                                            });
                                        }
                                    });
                                })
                                .detach();
                            });
                        }
                    }),
            )
            .into_any_element(),
        !has_secret,
        cx,
    )];

    if let Some(secret) = app.settings_created_key_secret.clone() {
        let secret_clip = secret.clone();
        create_rows.push(settings_row(
            "Generated secret",
            Some("Copy this token now — it is only shown once.".into()),
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(8.0))
                        .bg(c.surface_secondary)
                        .border_1()
                        .border_color(c.border)
                        .text_size(px(12.0))
                        .text_color(c.foreground)
                        .overflow_hidden()
                        .child(secret),
                )
                .child(
                    Button::new("apikey-copy-secret")
                        .label("Copy")
                        .secondary()
                        .with_size(HeroSize::Sm)
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                    secret_clip.clone(),
                                ));
                                entity.update(cx, |this, cx| {
                                    this.set_toast("Copied API key to clipboard", cx);
                                });
                            }
                        }),
                )
                .into_any_element(),
            true,
            cx,
        ));
    }

    let mut existing_rows = Vec::new();
    if let Some(err) = &snap.error {
        if snap.data.is_none() {
            existing_rows.push(
                div()
                    .p(px(16.0))
                    .child(
                        Alert::new()
                            .danger()
                            .title("Unable to load API keys")
                            .description(err.message.clone()),
                    )
                    .into_any_element(),
            );
        }
    } else if let Some(resp) = &snap.data {
        if resp.items.is_empty() {
            existing_rows.push(
                div()
                    .px(px(20.0))
                    .py(px(28.0))
                    .text_size(px(14.0))
                    .text_color(c.muted)
                    .child("No API keys created yet.")
                    .into_any_element(),
            );
        } else {
            let len = resp.items.len();
            for (idx, key) in resp.items.iter().enumerate() {
                let kname = key.name.clone();
                let key_id = key.id;
                let last_used = key
                    .last_used_at
                    .as_ref()
                    .map(format_date)
                    .unwrap_or_else(|| "Never".to_string());
                existing_rows.push(settings_row(
                    key.name.clone(),
                    Some(
                        format!(
                            "Created {} · Last used {}",
                            format_date(&key.created_at),
                            last_used
                        )
                        .into(),
                    ),
                    div()
                        .id(SharedString::from(format!("apikey-rev-{idx}")))
                        .size(px(30.0))
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(c.surface_secondary))
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    let api = this.api.clone();
                                    this.query_client.update(cx, |qc, cx| {
                                        queries::mutate_revoke_api_key(qc, api, key_id, cx);
                                    });
                                    this.set_toast(format!("Revoking API key \"{kname}\"…"), cx);
                                });
                            }
                        })
                        .child(icon_svg(icons::TRASH_BIN, 15.0, c.muted))
                        .into_any_element(),
                    idx + 1 == len,
                    cx,
                ));
            }
        }
    } else {
        existing_rows.push(
            div()
                .w_full()
                .py(px(40.0))
                .flex()
                .items_center()
                .justify_center()
                .child(Spinner::new().lg())
                .into_any_element(),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap(px(24.0))
        .child(settings_page_header(
            "API Keys",
            "Create personal API keys for desktop clients, CLI scripts, and automation.",
            vec![],
            cx,
        ))
        .child(settings_section(
            "Create API key",
            Some("Generate a new API key (X-Api-Key) scoped to your Teldrive account."),
            vec![],
            create_rows,
            cx,
        ))
        .child(settings_section(
            "Existing keys",
            Some("Revoke any key you no longer use."),
            vec![],
            existing_rows,
            cx,
        ))
        .into_any_element()
}

fn render_uploads(app: &mut TeldriveApp, cx: &mut Context<TeldriveApp>) -> AnyElement {
    let entity = cx.entity();
    let encrypt = app.pref_upload_encrypt;
    let conflict = app.pref_upload_conflict;
    let concurrency = app.pref_upload_concurrency;
    let part_size = app.pref_upload_part_size_mib;

    let conflict_opts = [("rename", "Rename"), ("replace", "Replace"), ("fail", "Fail")];
    let conflict_idx = conflict_opts
        .iter()
        .position(|(v, _)| *v == conflict)
        .unwrap_or(0);
    let conflict_open = app.open_select_id == Some("select-upload-conflict");
    let conflict_row = div().w(px(190.0)).child(
        Select::new(
            "select-upload-conflict",
            conflict_opts.iter().map(|(_, l)| SharedString::from(*l)).collect(),
        )
        .selected(Some(conflict_idx))
        .open(conflict_open)
        .on_toggle({
            let entity = entity.clone();
            move |_, _, cx| {
                entity.update(cx, |this, cx| {
                    this.toggle_select("select-upload-conflict", cx);
                });
            }
        })
        .on_select({
            let entity = entity.clone();
            move |idx, _, cx| {
                if let Some(&(val, lbl)) = conflict_opts.get(*idx) {
                    entity.update(cx, |this, cx| {
                        this.pref_upload_conflict = val;
                        this.open_select_id = None;
                        this.save_prefs();
                        this.set_toast(format!("Conflict policy set to {lbl}"), cx);
                    });
                }
            }
        })
        .on_close({
            let entity = entity.clone();
            move |_, cx| {
                entity.update(cx, |this, cx| {
                    this.close_select("select-upload-conflict", cx);
                });
            }
        }),
    );

    let rows = vec![
        settings_row(
            "Encryption",
            Some("Encrypt uploaded file chunks before storing them in Telegram channels.".into()),
            Switch::new("pref-upload-encrypt")
                .checked(encrypt)
                .label("Encrypt uploads")
                .on_change({
                    let entity = entity.clone();
                    move |checked, _, cx| {
                        let checked = *checked;
                        entity.update(cx, |this, cx| {
                            this.pref_upload_encrypt = checked;
                            this.save_prefs();
                            cx.notify();
                        });
                    }
                })
                .into_any_element(),
            false,
            cx,
        ),
        settings_row(
            "Name conflicts",
            Some("Choose how Teldrive handles files with the same name in a folder.".into()),
            conflict_row.into_any_element(),
            false,
            cx,
        ),
        settings_row(
            "Concurrency",
            Some("Number of parallel chunk uploads (1–12).".into()),
            NumberField::new("pref-upload-concurrency", concurrency)
                .min(1.0)
                .max(12.0)
                .step(1.0)
                .on_change({
                    let entity = entity.clone();
                    move |val, _, cx| {
                        let val = *val;
                        entity.update(cx, |this, cx| {
                            this.pref_upload_concurrency = val.clamp(1.0, 12.0);
                            this.save_prefs();
                            cx.notify();
                        });
                    }
                })
                .into_any_element(),
            false,
            cx,
        ),
        settings_row(
            "Part size",
            Some("Preferred chunk size for multipart uploads (64–2048 MiB).".into()),
            NumberField::new("pref-upload-part-size", part_size)
                .min(64.0)
                .max(2048.0)
                .step(64.0)
                .suffix("MiB")
                .on_change({
                    let entity = entity.clone();
                    move |val, _, cx| {
                        let val = *val;
                        entity.update(cx, |this, cx| {
                            this.pref_upload_part_size_mib = val.clamp(64.0, 2048.0);
                            this.save_prefs();
                            cx.notify();
                        });
                    }
                })
                .into_any_element(),
            true,
            cx,
        ),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(24.0))
        .child(settings_page_header(
            "Uploads",
            "Configure encryption, conflict resolution, concurrency, and chunk sizes.",
            vec![],
            cx,
        ))
        .child(settings_section(
            "Upload behavior",
            Some("Defaults applied when uploading files from this client."),
            vec![],
            rows,
            cx,
        ))
        .into_any_element()
}

fn render_appearance(app: &mut TeldriveApp, cx: &mut Context<TeldriveApp>) -> AnyElement {
    let entity = cx.entity();
    let choice = app.pref_theme_choice;
    let locale = app.pref_locale;
    let thumbs = app.pref_thumbnails;
    let thumb_w = app.pref_thumbnail_width;
    let show_enc = app.pref_show_encryption;

    let theme_buttons = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(
            Button::new("app-theme-system")
                .label("System")
                .with_size(HeroSize::Sm)
                .full_width(true)
                .variant(if choice == ThemeChoice::System {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                })
                .on_click({
                    let entity = entity.clone();
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            this.pref_theme_choice = ThemeChoice::System;
                            crate::prefs::save_theme(ThemeChoice::System);
                            cx.notify();
                        });
                    }
                }),
        )
        .child(
            Button::new("app-theme-light")
                .label("Light")
                .with_size(HeroSize::Sm)
                .full_width(true)
                .variant(if choice == ThemeChoice::Light {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                })
                .on_click({
                    let entity = entity.clone();
                    move |_, _, cx| {
                        theme::apply_teldrive_theme(false, cx);
                        entity.update(cx, |this, cx| {
                            this.pref_theme_choice = ThemeChoice::Light;
                            crate::prefs::save_theme(ThemeChoice::Light);
                            cx.notify();
                        });
                    }
                }),
        )
        .child(
            Button::new("app-theme-dark")
                .label("Dark")
                .with_size(HeroSize::Sm)
                .full_width(true)
                .variant(if choice == ThemeChoice::Dark {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                })
                .on_click({
                    let entity = entity.clone();
                    move |_, _, cx| {
                        theme::apply_teldrive_theme(true, cx);
                        entity.update(cx, |this, cx| {
                            this.pref_theme_choice = ThemeChoice::Dark;
                            crate::prefs::save_theme(ThemeChoice::Dark);
                            cx.notify();
                        });
                    }
                }),
        );

    let locales = [
        ("en", "English"),
        ("zh-CN", "简体中文"),
        ("es", "Español"),
        ("de", "Deutsch"),
        ("ru", "Русский"),
        ("hi", "हिन्दी"),
    ];
    let lang_idx = locales.iter().position(|(c, _)| *c == locale).unwrap_or(0);
    let lang_open = app.open_select_id == Some("select-appearance-lang");
    let lang_grid = div().w(px(220.0)).child(
        Select::new(
            "select-appearance-lang",
            locales.iter().map(|(_, l)| SharedString::from(*l)).collect(),
        )
        .selected(Some(lang_idx))
        .open(lang_open)
        .on_toggle({
            let entity = entity.clone();
            move |_, _, cx| {
                entity.update(cx, |this, cx| {
                    this.toggle_select("select-appearance-lang", cx);
                });
            }
        })
        .on_select({
            let entity = entity.clone();
            move |idx, _, cx| {
                if let Some(&(code, native)) = locales.get(*idx) {
                    entity.update(cx, |this, cx| {
                        this.pref_locale = code;
                        this.open_select_id = None;
                        this.save_prefs();
                        this.set_toast(format!("Language set to {native}"), cx);
                    });
                }
            }
        })
        .on_close({
            let entity = entity.clone();
            move |_, cx| {
                entity.update(cx, |this, cx| {
                    this.close_select("select-appearance-lang", cx);
                });
            }
        }),
    );

    div()
        .flex()
        .flex_col()
        .gap(px(24.0))
        .child(settings_page_header(
            "Appearance",
            "Customize theme, interface language, thumbnails, and file indicators.",
            vec![],
            cx,
        ))
        .child(settings_section(
            "Theme",
            Some("Switch between Teldrive Light and Warm Cinema Dark palettes."),
            vec![],
            vec![settings_row(
                "Color mode",
                Some("Applies immediately across all views and modals.".into()),
                theme_buttons.into_any_element(),
                true,
                cx,
            )],
            cx,
        ))
        .child(settings_section(
            "Language",
            Some("Select the display language for Teldrive."),
            vec![],
            vec![settings_row(
                "Interface language",
                Some("Changes labels, dates, and formatting.".into()),
                lang_grid.into_any_element(),
                true,
                cx,
            )],
            cx,
        ))
        .child(settings_section(
            "Thumbnails",
            Some("Control preview thumbnails shown in file lists and grids."),
            vec![],
            vec![
                settings_row(
                    "Show thumbnails",
                    None,
                    Switch::new("pref-thumbnails")
                        .checked(thumbs)
                        .label("Show thumbnails")
                        .on_change({
                            let entity = entity.clone();
                            move |checked, _, cx| {
                                let checked = *checked;
                                entity.update(cx, |this, cx| {
                                    this.pref_thumbnails = checked;
                                    this.save_prefs();
                                    cx.notify();
                                });
                            }
                        })
                        .into_any_element(),
                    false,
                    cx,
                ),
                settings_row(
                    "Thumbnail width",
                    Some("Target width in pixels for generated preview thumbnails (64–1024 px).".into()),
                    NumberField::new("pref-thumb-width", thumb_w)
                        .min(64.0)
                        .max(1024.0)
                        .step(16.0)
                        .suffix("px")
                        .disabled(!thumbs)
                        .on_change({
                            let entity = entity.clone();
                            move |val, _, cx| {
                                let val = *val;
                                entity.update(cx, |this, cx| {
                                    this.pref_thumbnail_width = val.clamp(64.0, 1024.0);
                                    this.save_prefs();
                                    cx.notify();
                                });
                            }
                        })
                        .into_any_element(),
                    true,
                    cx,
                ),
            ],
            cx,
        ))
        .child(settings_section(
            "Encryption indicator",
            Some("Show lock icons next to encrypted files in the file browser."),
            vec![],
            vec![settings_row(
                "Show encryption indicator",
                None,
                Switch::new("pref-show-enc")
                    .checked(show_enc)
                    .label("Show encryption indicator")
                    .on_change({
                        let entity = entity.clone();
                        move |checked, _, cx| {
                            let checked = *checked;
                            entity.update(cx, |this, cx| {
                                this.pref_show_encryption = checked;
                                this.save_prefs();
                                cx.notify();
                            });
                        }
                    })
                    .into_any_element(),
                true,
                cx,
            )],
            cx,
        ))
        .into_any_element()
}

fn render_reader(app: &mut TeldriveApp, cx: &mut Context<TeldriveApp>) -> AnyElement {
    let c = cx.hero_theme().colors;
    let entity = cx.entity();
    let enabled = app.pref_reader_cache_enabled;
    let limit = app.pref_reader_cache_limit_mib;
    let files = app.pref_reader_cache_files;
    let bytes = app.pref_reader_cache_bytes;

    let limits: [(u32, &str); 6] = [
        (32, "32 MB"),
        (64, "64 MB"),
        (128, "128 MB"),
        (256, "256 MB"),
        (512, "512 MB"),
        (1024, "1 GB"),
    ];
    let limit_idx = limits.iter().position(|(m, _)| *m == limit).unwrap_or(3);
    let limit_open = app.open_select_id == Some("select-reader-limit");
    let limit_pills = div().w(px(190.0)).child(
        Select::new(
            "select-reader-limit",
            limits.iter().map(|(_, l)| SharedString::from(*l)).collect(),
        )
        .selected(Some(limit_idx))
        .open(limit_open)
        .disabled(!enabled)
        .on_toggle({
            let entity = entity.clone();
            move |_, _, cx| {
                entity.update(cx, |this, cx| {
                    this.toggle_select("select-reader-limit", cx);
                });
            }
        })
        .on_select({
            let entity = entity.clone();
            move |idx, _, cx| {
                if let Some(&(mib, _)) = limits.get(*idx) {
                    entity.update(cx, |this, cx| {
                        this.pref_reader_cache_limit_mib = mib;
                        this.open_select_id = None;
                        crate::prefs::trim_reader_cache(mib);
                        let (files, bytes) = crate::prefs::reader_cache_usage();
                        this.pref_reader_cache_files = files;
                        this.pref_reader_cache_bytes = bytes;
                        this.save_prefs();
                        cx.notify();
                    });
                }
            }
        })
        .on_close({
            let entity = entity.clone();
            move |_, cx| {
                entity.update(cx, |this, cx| {
                    this.close_select("select-reader-limit", cx);
                });
            }
        }),
    );

    let rows = vec![
        settings_row(
            "Enable document cache",
            Some("Keep recently opened PDFs and documents locally for faster reopening.".into()),
            Switch::new("pref-reader-cache")
                .checked(enabled)
                .label("Cache documents")
                .on_change({
                    let entity = entity.clone();
                    move |checked, _, cx| {
                        let checked = *checked;
                        entity.update(cx, |this, cx| {
                            this.pref_reader_cache_enabled = checked;
                            this.save_prefs();
                            cx.notify();
                        });
                    }
                })
                .into_any_element(),
            false,
            cx,
        ),
        settings_row(
            "Cache size limit",
            Some("Maximum local storage allocated for cached documents.".into()),
            limit_pills.into_any_element(),
            false,
            cx,
        ),
        settings_row(
            "Cache usage",
            Some("Cached files are cleared automatically when you sign out.".into()),
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(c.muted)
                        .child(format!("{files} files · {}", format_bytes(bytes as i64))),
                )
                .child(
                    Button::new("reader-clear-cache")
                        .label("Clear cache")
                        .secondary()
                        .with_size(HeroSize::Sm)
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    crate::prefs::clear_reader_cache();
                                    let (files, bytes) = crate::prefs::reader_cache_usage();
                                    this.pref_reader_cache_files = files;
                                    this.pref_reader_cache_bytes = bytes;
                                    this.set_toast("Cleared local document cache", cx);
                                });
                            }
                        }),
                )
                .into_any_element(),
            true,
            cx,
        ),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(24.0))
        .child(settings_page_header(
            "Reader",
            "Configure local document caching and offline reader storage.",
            vec![],
            cx,
        ))
        .child(settings_section(
            "Document cache",
            Some("Control how opened PDFs and documents are cached on this device."),
            vec![],
            rows,
            cx,
        ))
        .into_any_element()
}

fn render_player(app: &mut TeldriveApp, cx: &mut Context<TeldriveApp>) -> AnyElement {
    let c = cx.hero_theme().colors;
    let entity = cx.entity();
    let font_family = app.pref_caption_font_family;
    let font_size = app.pref_caption_font_size;
    let edge_style = app.pref_caption_edge_style;
    let font_scale = app.pref_caption_font_scale;
    let text_opacity = app.pref_caption_text_opacity;
    let bg_opacity = app.pref_caption_bg_opacity;
    let line_height = app.pref_caption_line_height;

    let preview_px = ((match font_size {
        "small" => 13.0,
        "large" => 20.0,
        _ => 16.0,
    }) * (font_scale / 100.0)) as f32;

    let open_select = app.open_select_id;
    let make_choices = |prefix: &'static str,
                        current: &'static str,
                        items: &'static [(&'static str, &'static str)],
                        on_pick: fn(&mut TeldriveApp, &'static str)| {
        let selected_idx = items.iter().position(|(v, _)| *v == current).unwrap_or(0);
        div()
            .w(px(190.0))
            .child(
                Select::new(
                    prefix,
                    items.iter().map(|(_, l)| SharedString::from(*l)).collect(),
                )
                .selected(Some(selected_idx))
                .open(open_select == Some(prefix))
                .on_toggle({
                    let entity = entity.clone();
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            this.toggle_select(prefix, cx);
                        });
                    }
                })
                .on_select({
                    let entity = entity.clone();
                    move |idx, _, cx| {
                        if let Some(&(val, _)) = items.get(*idx) {
                            entity.update(cx, |this, cx| {
                                on_pick(this, val);
                                this.open_select_id = None;
                                this.save_prefs();
                                cx.notify();
                            });
                        }
                    }
                })
                .on_close({
                    let entity = entity.clone();
                    move |_, cx| {
                        entity.update(cx, |this, cx| {
                            this.close_select(prefix, cx);
                        });
                    }
                }),
            )
            .into_any_element()
    };


    let preview_font = match font_family {
        "serif" => "Georgia",
        "monospace" => "monospace",
        _ => "Inter",
    };
    let preview_bg = gpui::hsla(0.0, 0.0, 0.0, (bg_opacity as f32 / 100.0).clamp(0.0, 1.0));
    let preview_fg = gpui::hsla(0.0, 0.0, 1.0, (text_opacity as f32 / 100.0).clamp(0.0, 1.0));
    let preview_lh = px((preview_px * line_height as f32).max(preview_px));

    let caption_rows = vec![
        // Live caption preview matching `CaptionSettings` in `caption-settings.tsx`
        div()
            .w_full()
            .p(px(20.0))
            .border_b_1()
            .border_color(c.border)
            .child(
                div()
                    .w_full()
                    .min_h(px(96.0))
                    .rounded(px(12.0))
                    .bg(gpui::rgb(0x09090b))
                    .p(px(20.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .rounded(px(6.0))
                            .px(px(12.0))
                            .py(px(8.0))
                            .bg(preview_bg)
                            .when(edge_style == "outline", |d| {
                                d.border_1().border_color(gpui::hsla(0.0, 0.0, 1.0, 0.35))
                            })
                            .when(edge_style == "shadow", |d| d.shadow_md())
                            .font_family(preview_font)
                            .text_size(px(preview_px))
                            .line_height(preview_lh)
                            .text_color(preview_fg)
                            .child("The quick brown fox jumps over the lazy dog."),
                    ),
            )
            .into_any_element(),
        settings_row(
            "Font family",
            None,
            make_choices(
                "cap-font",
                font_family,
                &[("sans", "Sans"), ("serif", "Serif"), ("monospace", "Mono")],
                |a, v| a.pref_caption_font_family = v,
            ),
            false,
            cx,
        ),
        settings_row(
            "Font size",
            None,
            make_choices(
                "cap-size",
                font_size,
                &[("small", "Small"), ("medium", "Medium"), ("large", "Large")],
                |a, v| a.pref_caption_font_size = v,
            ),
            false,
            cx,
        ),
        settings_row(
            "Edge style",
            None,
            make_choices(
                "cap-edge",
                edge_style,
                &[("none", "None"), ("shadow", "Shadow"), ("outline", "Outline")],
                |a, v| a.pref_caption_edge_style = v,
            ),
            false,
            cx,
        ),
        settings_row(
            "Font scale",
            None,
            NumberField::new("cap-scale", font_scale)
                .min(50.0)
                .max(200.0)
                .step(5.0)
                .suffix("%")
                .on_change({
                    let entity = entity.clone();
                    move |val, _, cx| {
                        let val = *val;
                        entity.update(cx, |this, cx| {
                            this.pref_caption_font_scale = val.clamp(50.0, 200.0);
                            this.save_prefs();
                            cx.notify();
                        });
                    }
                })
                .into_any_element(),
            false,
            cx,
        ),
        settings_row(
            "Text opacity",
            None,
            NumberField::new("cap-text-op", text_opacity)
                .min(0.0)
                .max(100.0)
                .step(5.0)
                .suffix("%")
                .on_change({
                    let entity = entity.clone();
                    move |val, _, cx| {
                        let val = *val;
                        entity.update(cx, |this, cx| {
                            this.pref_caption_text_opacity = val.clamp(0.0, 100.0);
                            this.save_prefs();
                            cx.notify();
                        });
                    }
                })
                .into_any_element(),
            false,
            cx,
        ),
        settings_row(
            "Background opacity",
            None,
            NumberField::new("cap-bg-op", bg_opacity)
                .min(0.0)
                .max(100.0)
                .step(5.0)
                .suffix("%")
                .on_change({
                    let entity = entity.clone();
                    move |val, _, cx| {
                        let val = *val;
                        entity.update(cx, |this, cx| {
                            this.pref_caption_bg_opacity = val.clamp(0.0, 100.0);
                            this.save_prefs();
                            cx.notify();
                        });
                    }
                })
                .into_any_element(),
            false,
            cx,
        ),
        settings_row(
            "Line height",
            None,
            NumberField::new("cap-lh", line_height)
                .min(1.0)
                .max(2.0)
                .step(0.05)
                .suffix("×")
                .on_change({
                    let entity = entity.clone();
                    move |val, _, cx| {
                        let val = *val;
                        entity.update(cx, |this, cx| {
                            this.pref_caption_line_height = val.clamp(1.0, 2.0);
                            this.save_prefs();
                            cx.notify();
                        });
                    }
                })
                .into_any_element(),
            true,
            cx,
        ),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(24.0))
        .child(settings_page_header(
            "Player",
            "Customize subtitle caption styling for the built-in mpv player.",
            vec![],
            cx,
        ))
        .child(settings_section(
            "Caption appearance",
            Some("Customize subtitle font, edge style, opacity, and spacing."),
            vec![
                Button::new("cap-reset")
                    .label("Reset")
                    .secondary()
                    .with_size(HeroSize::Sm)
                    .on_click({
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                this.pref_caption_font_family = "sans";
                                this.pref_caption_font_size = "medium";
                                this.pref_caption_edge_style = "shadow";
                                this.pref_caption_font_scale = 100.0;
                                this.pref_caption_text_opacity = 100.0;
                                this.pref_caption_bg_opacity = 0.0;
                                this.pref_caption_line_height = 1.35;
                                this.save_prefs();
                                this.set_toast("Reset caption preferences to defaults", cx);
                            });
                        }
                    })
                    .into_any_element(),
                Button::new("cap-save")
                    .label("Save")
                    .primary()
                    .with_size(HeroSize::Sm)
                    .on_click({
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                this.save_prefs();
                                this.set_toast("Saved caption preferences", cx);
                            });
                        }
                    })
                    .into_any_element(),
            ],
            caption_rows,
            cx,
        ))
        .into_any_element()
}

fn render_periodic_jobs(
    app: &mut TeldriveApp,
    _window: &mut Window,
    cx: &mut Context<TeldriveApp>,
) -> AnyElement {
    let c = cx.hero_theme().colors;
    let api = app.api.clone();
    let entity = cx.entity();
    let snap = app.query_client.update(cx, |qc, cx| {
        let _ = queries::ensure_periodic_job_catalog(qc, api.clone(), cx);
        queries::ensure_periodic_jobs(qc, api, cx)
    });

    let mut cards = div().flex().flex_col().gap(px(12.0));
    if let Some(err) = &snap.error {
        if snap.data.is_none() {
            cards = cards.child(
                Alert::new()
                    .danger()
                    .title("Unable to load periodic jobs")
                    .description(err.message.clone()),
            );
        }
    } else if let Some(resp) = &snap.data {
        if resp.jobs.is_empty() {
            cards = cards.child(
                Alert::new()
                    .title("No periodic jobs configured")
                    .description("Create a scheduled maintenance job or reset default schedules."),
            );
        } else {
            for (idx, job) in resp.jobs.iter().enumerate() {
                let job_id = job.id.clone();
                let paused = job.paused;
                let next_run = if paused {
                    "Paused".to_string()
                } else {
                    format_date(&job.next_run_at)
                };

                let detail_cell = |lbl: &'static str, val: String| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(div().text_size(px(12.0)).text_color(c.muted).child(lbl))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(c.foreground)
                                .overflow_hidden()
                                .child(val),
                        )
                };

                cards = cards.child(
                    Card::new()
                        .w_full()
                        .p(px(16.0))
                        .border_1()
                        .border_color(c.border)
                        .bg(c.surface)
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(16.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(12.0))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(8.0))
                                                .child(
                                                    div()
                                                        .text_size(px(14.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(c.foreground)
                                                        .child(job.id.clone()),
                                                )
                                                .child(
                                                    Chip::new(if paused {
                                                        "Paused"
                                                    } else {
                                                        "Active"
                                                    })
                                                    .soft()
                                                    .color(if paused {
                                                        HeroColor::Warning
                                                    } else {
                                                        HeroColor::Success
                                                    })
                                                    .with_size(HeroSize::Sm),
                                                )
                                                .child(
                                                    Chip::new(job.kind.clone())
                                                        .soft()
                                                        .with_size(HeroSize::Sm),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .w_full()
                                                .flex()
                                                .flex_row()
                                                .items_start()
                                                .gap(px(16.0))
                                                .child(detail_cell(
                                                    "Schedule",
                                                    format!(
                                                        "{} ({})",
                                                        job.cron_expression, job.cron_timezone
                                                    ),
                                                ))
                                                .child(detail_cell("Next run", next_run))
                                                .child(detail_cell("Queue", job.queue.clone()))
                                                .child(detail_cell(
                                                    "Max attempts",
                                                    job.max_attempts.to_string(),
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(job_icon_btn(
                                            SharedString::from(format!("pj-edit-{idx}")),
                                            icons::PENCIL,
                                            c.foreground,
                                            c.surface_secondary,
                                            {
                                                let entity = entity.clone();
                                                let job_clone = job.clone();
                                                move |_, window, cx| {
                                                    entity.update(cx, |this, cx| {
                                                        this.open_periodic_job_editor(
                                                            Some(&job_clone),
                                                            window,
                                                            cx,
                                                        );
                                                    });
                                                }
                                            },
                                        ))
                                        .child(job_icon_btn(
                                            SharedString::from(format!("pj-run-{idx}")),
                                            icons::PLAY,
                                            c.foreground,
                                            c.surface_secondary,
                                            {
                                                let entity = entity.clone();
                                                let job_id = job_id.clone();
                                                move |_, _, cx| {
                                                    entity.update(cx, |this, cx| {
                                                        let api = this.api.clone();
                                                        this.query_client.update(cx, |qc, cx| {
                                                            queries::mutate_run_periodic_job(
                                                                qc,
                                                                api,
                                                                job_id.clone(),
                                                                cx,
                                                            );
                                                        });
                                                        this.set_toast(
                                                            format!(
                                                                "Triggered immediate run for {job_id}"
                                                            ),
                                                            cx,
                                                        );
                                                    });
                                                }
                                            },
                                        ))
                                        .child(job_icon_btn(
                                            SharedString::from(format!("pj-toggle-{idx}")),
                                            if paused { icons::PLAY } else { icons::PAUSE },
                                            c.foreground,
                                            c.surface_secondary,
                                            {
                                                let entity = entity.clone();
                                                let job_id = job_id.clone();
                                                move |_, _, cx| {
                                                    entity.update(cx, |this, cx| {
                                                        let api = this.api.clone();
                                                        this.query_client.update(cx, |qc, cx| {
                                                            queries::mutate_toggle_periodic_job(
                                                                qc,
                                                                api,
                                                                job_id.clone(),
                                                                !paused,
                                                                cx,
                                                            );
                                                        });
                                                        let verb = if paused {
                                                            "Resuming"
                                                        } else {
                                                            "Pausing"
                                                        };
                                                        this.set_toast(
                                                            format!("{verb} periodic job {job_id}…"),
                                                            cx,
                                                        );
                                                    });
                                                }
                                            },
                                        ))
                                        .child(job_icon_btn(
                                            SharedString::from(format!("pj-del-{idx}")),
                                            icons::TRASH_BIN,
                                            c.danger,
                                            c.surface_secondary,
                                            {
                                                let entity = entity.clone();
                                                let job_id = job_id.clone();
                                                move |_, _, cx| {
                                                    entity.update(cx, |this, cx| {
                                                        let api = this.api.clone();
                                                        this.query_client.update(cx, |qc, cx| {
                                                            queries::mutate_delete_periodic_job(
                                                                qc,
                                                                api,
                                                                job_id.clone(),
                                                                cx,
                                                            );
                                                        });
                                                        this.set_toast(
                                                            format!("Deleting periodic job {job_id}…"),
                                                            cx,
                                                        );
                                                    });
                                                }
                                            },
                                        )),
                                ),
                        ),
                );
            }
        }
    } else {
        cards = cards.child(
            Card::new().p(px(40.0)).child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Spinner::new().lg()),
            ),
        );
    }

    div()
        .flex()
        .flex_col()
        .gap(px(20.0))
        .child(settings_page_header(
            "Periodic Jobs",
            "Manage recurring background maintenance, cleanup, and sync schedules.",
            vec![
                Button::new("pj-reset-btn")
                    .label("Reset defaults")
                    .secondary()
                    .with_size(HeroSize::Sm)
                    .on_click({
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                let api = this.api.clone();
                                this.query_client.update(cx, |qc, cx| {
                                    queries::mutate_reset_periodic_jobs(qc, api, cx);
                                });
                                this.set_toast("Resetting periodic jobs to defaults…", cx);
                            });
                        }
                    })
                    .into_any_element(),
                Button::new("pj-add-btn")
                    .label("Add periodic job")
                    .primary()
                    .with_size(HeroSize::Sm)
                    .on_click({
                        let entity = entity.clone();
                        move |_, window, cx| {
                            entity.update(cx, |this, cx| {
                                this.open_periodic_job_editor(None, window, cx);
                            });
                        }
                    })
                    .into_any_element(),
            ],
            cx,
        ))
        .child(cards)
        .into_any_element()
}

fn job_icon_btn(
    id: SharedString,
    icon_path: &'static str,
    color: gpui::Hsla,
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
        .child(icon_svg(icon_path, 15.0, color))
}
