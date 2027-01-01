//! Native GPUI desktop port of Teldrive UI built on HeroUI v3 (`heroui-components`),
//! exact Teldrive OKLCH theme tokens (`theme.rs`), embedded Gravity UI / Icon Park SVGs
//! + Geist font (`assets.rs`), OpenAPI 3.0 codegen (`teldrive-api` via Progenitor),
//! and TanStack Router + Query runtime semantics (`gpui-tanstack`).

mod assets;
mod format;
mod prefs;
mod preview;
mod queries;
mod router;
mod settings_view;
mod tasks_view;
mod theme;
mod views;

use std::collections::{BTreeSet, HashMap};
use std::str::FromStr;

use gpui::{
    App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable as _,
    FontWeight, InteractiveElement as _, IntoElement, KeyBinding, KeyDownEvent, MouseButton,
    ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled,
    TaskExt as _, TitlebarOptions, Window, WindowBounds, WindowOptions, actions, div,
    prelude::FluentBuilder as _, px, size,
};
use gpui_base::{Scrollbar, ScrollbarMode};
use gpui_tanstack::{QueryClient, RouteTransition, Router};
use heroui_components::{
    ActiveHeroTheme as _, Avatar, Button, Checkbox, HeroSize, Input, InputState, Kbd, Label, Modal,
    Oklch, PopoverCard, Separator, Sizable as _, Switch, ThemeMode, ToastId, ToastOptions,
    ToastPosition, Toaster, ToasterState,
};
use teldrive_api::{
    TeldriveApi,
    types::{
        FileKind, SharePermission, TelegramCodeVerifyRequest, TelegramCodeVerifyRequestCode,
        TelegramLoginStartRequest, TelegramLoginStartRequestPhoneNumber,
        TelegramPasswordVerifyRequest, TelegramPasswordVerifyRequestPassword,
        TelegramQrLoginPollRequest,
    },
};
use uuid::Uuid;

use crate::assets::{FONT_SANS, icon_svg, icons};
use crate::router::{
    FilesSearch, SearchParams, SettingsTab, SharedBrowseParams, TaskSearch, TeldriveRoute,
};

actions!(teldrive, [FocusSearch, CloseOverlay, NavigateUp]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginMethod {
    Phone,
    Qr,
    Cookie,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginStep {
    Phone,
    Code,
    Password,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    System,
    #[default]
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardMode {
    Cut,
    Copy,
}

#[derive(Clone, Debug)]
pub struct FileClipboard {
    pub mode: ClipboardMode,
    pub ids: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum ActiveModal {
    CreateFolder,
    Rename { id: String, current_name: String },
    Share { id: String, name: String },
    ConfirmTrash { ids: Vec<String> },
    ConfirmPurge { id: Uuid, name: String },
    ConfirmEmptyTrash,
}

#[derive(Clone, Debug)]
pub struct DemoUserRow {
    pub user_id: i64,
    pub display_name: String,
    pub username: String,
    pub role: &'static str,
    pub disabled: bool,
}

pub struct TeldriveApp {
    pub api: TeldriveApi,
    pub router: Entity<Router<TeldriveRoute>>,
    pub query_client: Entity<QueryClient>,
    pub focus_handle: FocusHandle,
    pub sidebar_collapsed: bool,
    pub mobile_sidebar_open: bool,
    pub account_menu_open: bool,
    pub demo_mode: bool,
    pub login_method: LoginMethod,
    pub login_step: LoginStep,
    pub login_flow_id: Option<Uuid>,
    pub login_pending: bool,
    pub login_error: Option<SharedString>,
    pub qr_flow_id: Option<Uuid>,
    pub qr_url: Option<String>,
    pub qr_polling: bool,
    pub server_url_input: Entity<InputState>,
    pub cookie_input: Entity<InputState>,
    pub connecting: bool,
    pub auth_checking: bool,
    pub refresh_loop_active: bool,
    pub connection_status: Option<(bool, SharedString)>,
    pub login_phone_input: Entity<InputState>,
    pub login_code_input: Entity<InputState>,
    pub login_password_input: Entity<InputState>,
    pub search_input: Entity<InputState>,
    pub modal_input: Entity<InputState>,
    pub share_password_input: Entity<InputState>,
    pub settings_users_search: Entity<InputState>,
    pub settings_channel_name: Entity<InputState>,
    pub settings_bot_tokens: Entity<InputState>,
    pub settings_api_key_name: Entity<InputState>,
    pub tasks_search_input: Entity<InputState>,
    pub settings_created_key_secret: Option<String>,
    pub demo_users: Vec<DemoUserRow>,
    pub pref_theme_choice: ThemeChoice,
    pub pref_locale: &'static str,
    pub pref_thumbnails: bool,
    pub pref_thumbnail_width: f64,
    pub pref_show_encryption: bool,
    pub pref_upload_encrypt: bool,
    pub pref_upload_conflict: &'static str,
    pub pref_upload_concurrency: f64,
    pub pref_upload_part_size_mib: f64,
    pub pref_reader_cache_enabled: bool,
    pub pref_reader_cache_limit_mib: u32,
    pub pref_reader_cache_files: u32,
    pub pref_reader_cache_bytes: u64,
    pub pref_player_embedded_tracks: bool,
    pub pref_player_embedded_shares: bool,
    pub pref_caption_font_family: &'static str,
    pub pref_caption_font_size: &'static str,
    pub pref_caption_edge_style: &'static str,
    pub pref_caption_font_scale: f64,
    pub pref_caption_text_opacity: f64,
    pub pref_caption_bg_opacity: f64,
    pub pref_caption_line_height: f64,
    pub pref_caption_text_color: &'static str,
    pub pref_caption_bg_color: &'static str,
    pub pref_caption_edge_color: &'static str,
    pub selected_ids: BTreeSet<String>,
    pub selected_files_meta: HashMap<String, (String, FileKind)>,
    pub clipboard: Option<FileClipboard>,
    pub active_modal: Option<ActiveModal>,
    pub sort_menu_open: bool,
    pub upload_menu_open: bool,
    pub search_filters_open: bool,
    pub tasks_status_menu_open: bool,
    pub tasks_queues_menu_open: bool,
    pub split_secondary_path: String,
    pub storage_range_days: usize,
    pub storage_hovered_day: Option<usize>,
    pub share_public: bool,
    pub share_password_enabled: bool,
    pub share_permission: SharePermission,
    pub share_expiry_days: u32,
    pub share_created_url: Option<String>,
    pub toaster: Entity<ToasterState>,
    pub preview: Option<preview::PreviewState>,
    pub preview_media_loop_active: bool,
    pub preview_owned_fullscreen: bool,
    pub wayland_handles: Option<(usize, usize)>,
    pub preview_find_input: Entity<InputState>,
    pub pdf_password_input: Entity<InputState>,
    pub pdf_page_input: Entity<InputState>,
    pub preview_focus_handle: FocusHandle,
    pub main_outlet_scroll: ScrollHandle,
    pub files_scroll: ScrollHandle,
    pub search_scroll: ScrollHandle,
    pub shared_scroll: ScrollHandle,
}

impl TeldriveApp {
    fn new(
        initial_route: TeldriveRoute,
        start_demo: bool,
        initial_theme_choice: ThemeChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let api = TeldriveApi::from_persisted_or_env();
        let query_client = cx.new(|_| QueryClient::new());
        let router = cx.new(|_| {
            let mut r = Router::new(initial_route.clone());
            if !start_demo {
                let qc_loader = query_client.clone();
                let api_loader = api.clone();
                r.set_loader(move |route, _is_preload, cx| {
                    let api = api_loader.clone();
                    qc_loader.update(cx, |qc, cx| {
                        queries::preload_route(route, qc, api, cx);
                    });
                });
            }
            r
        });
        let toaster = cx.new(|_| ToasterState::new());
        cx.observe(&toaster, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search files…"));
        let modal_input = cx.new(|cx| InputState::new(window, cx).placeholder("Enter name…"));
        let share_password_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Optional share password…"));
        let server_url_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("https://teldrive.example.com")
        });
        let initial_url = api.display_server_url().to_string();
        server_url_input.update(cx, |input, cx| {
            input.set_value(initial_url, window, cx);
        });
        let cookie_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("teldrive_access=…; teldrive_refresh=… or JSON export")
        });
        let login_phone_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("+1 555 010 9988"));
        let login_code_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("12345"));
        let login_password_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Telegram 2FA password"));

        let settings_users_search = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search by username, name, or Telegram ID…")
        });
        let settings_channel_name =
            cx.new(|cx| InputState::new(window, cx).placeholder("My Teldrive Storage"));
        let settings_bot_tokens =
            cx.new(|cx| InputState::new(window, cx).placeholder("123456:ABC... (BotFather token)"));
        let settings_api_key_name =
            cx.new(|cx| InputState::new(window, cx).placeholder("Desktop / CLI client"));
        let tasks_search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search tasks by ID, type, queue, or message…")
        });
        let preview_find_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Find in file…"));
        let pdf_password_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Document password…"));
        let pdf_page_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Page"));

        if start_demo {
            query_client.update(cx, |qc, cx| queries::seed_demo_cache(qc, cx));
        }

        // Observe QueryClient, Router, and Search input for reactive updates.
        cx.observe(&query_client, |_, _, cx| cx.notify()).detach();
        cx.observe(&router, |_, _, cx| cx.notify()).detach();
        cx.observe(&settings_users_search, |_, _, cx| cx.notify()).detach();
        cx.observe(&tasks_search_input, |_, _, cx| cx.notify()).detach();
        cx.observe(&preview_find_input, |this, input, cx| {
            let text = input.read(cx).value().to_string();
            if let Some(ref mut p) = this.preview {
                match p.current_item().map(|i| i.kind) {
                    Some(preview::ViewerKind::Pdf) => p.pdf.set_find_query(text),
                    _ => p.code.set_find_query(text),
                }
                cx.notify();
            }
        })
        .detach();
        cx.observe(&search_input, |this, input, cx| {
            let text = input.read(cx).value().to_string();
            let current = this.router.read(cx).current().clone();
            match current {
                TeldriveRoute::Search(mut params) => {
                    if params.query != text {
                        params.query = text;
                        this.router
                            .update(cx, |r, cx| r.navigate(TeldriveRoute::Search(params), true, cx));
                    }
                }
                _ if !text.trim().is_empty() => {
                    let mut params = SearchParams::default();
                    params.query = text;
                    this.router
                        .update(cx, |r, cx| r.navigate(TeldriveRoute::Search(params), false, cx));
                }
                _ => {}
            }
        })
        .detach();

        // TanStack Router loader integration: automatically preload route queries on transition.
        let qc_for_sub = query_client.clone();
        cx.subscribe(
            &router,
            move |this, _, event: &RouteTransition<TeldriveRoute>, cx| {
                this.selected_ids.clear();
                this.sort_menu_open = false;
                this.upload_menu_open = false;
                this.tasks_status_menu_open = false;
                this.tasks_queues_menu_open = false;
                if !this.demo_mode {
                    let api = this.api.clone();
                    let target = event.to.clone();
                    qc_for_sub.update(cx, |qc, cx| {
                        queries::preload_route(&target, qc, api, cx);
                    });
                }
                cx.notify();
            },
        )
        .detach();

        if !start_demo && initial_route != TeldriveRoute::Login {
            let api_boot = api.clone();
            query_client.update(cx, |qc, cx| {
                queries::preload_route(&initial_route, qc, api_boot, cx);
            });
        }

        let demo_users = vec![
            DemoUserRow {
                user_id: 10042001,
                display_name: "Divyam".to_string(),
                username: "divyam".to_string(),
                role: "owner",
                disabled: false,
            },
            DemoUserRow {
                user_id: 10042002,
                display_name: "Aarav Sharma".to_string(),
                username: "aarav".to_string(),
                role: "admin",
                disabled: false,
            },
            DemoUserRow {
                user_id: 10042003,
                display_name: "Meera Patel".to_string(),
                username: "meera".to_string(),
                role: "user",
                disabled: false,
            },
        ];

        let mut app = Self {
            api,
            router,
            query_client,
            focus_handle,
            sidebar_collapsed: false,
            mobile_sidebar_open: false,
            account_menu_open: false,
            demo_mode: start_demo,
            login_method: LoginMethod::Phone,
            login_step: LoginStep::Phone,
            login_flow_id: None,
            login_pending: false,
            login_error: None,
            qr_flow_id: None,
            qr_url: None,
            qr_polling: false,
            server_url_input,
            cookie_input,
            connecting: false,
            auth_checking: false,
            refresh_loop_active: false,
            connection_status: None,
            login_phone_input,
            login_code_input,
            login_password_input,
            search_input,
            modal_input,
            share_password_input,
            settings_users_search,
            settings_channel_name,
            settings_bot_tokens,
            settings_api_key_name,
            tasks_search_input,
            settings_created_key_secret: None,
            demo_users,
            pref_theme_choice: initial_theme_choice,
            pref_locale: "en",
            pref_thumbnails: true,
            pref_thumbnail_width: 208.0,
            pref_show_encryption: true,
            pref_upload_encrypt: false,
            pref_upload_conflict: "rename",
            pref_upload_concurrency: 4.0,
            pref_upload_part_size_mib: 512.0,
            pref_reader_cache_enabled: true,
            pref_reader_cache_limit_mib: 256,
            pref_reader_cache_files: 14,
            pref_reader_cache_bytes: 48 * 1024 * 1024,
            pref_player_embedded_tracks: true,
            pref_player_embedded_shares: false,
            pref_caption_font_family: "sans",
            pref_caption_font_size: "medium",
            pref_caption_edge_style: "shadow",
            pref_caption_font_scale: 100.0,
            pref_caption_text_opacity: 100.0,
            pref_caption_bg_opacity: 0.0,
            pref_caption_line_height: 1.35,
            pref_caption_text_color: "#ffffff",
            pref_caption_bg_color: "#000000",
            pref_caption_edge_color: "#000000",
            selected_ids: BTreeSet::new(),
            selected_files_meta: HashMap::new(),
            clipboard: None,
            active_modal: None,
            sort_menu_open: false,
            upload_menu_open: false,
            search_filters_open: false,
            tasks_status_menu_open: false,
            tasks_queues_menu_open: false,
            split_secondary_path: "/".to_string(),
            storage_range_days: 60,
            storage_hovered_day: None,
            share_public: true,
            share_password_enabled: false,
            share_permission: SharePermission::Read,
            share_expiry_days: 7,
            share_created_url: None,
            toaster,
            preview: None,
            preview_media_loop_active: false,
            preview_owned_fullscreen: false,
            wayland_handles: None,
            preview_find_input,
            pdf_password_input,
            pdf_page_input,
            preview_focus_handle: cx.focus_handle(),
            main_outlet_scroll: ScrollHandle::new(),
            files_scroll: ScrollHandle::new(),
            search_scroll: ScrollHandle::new(),
            shared_scroll: ScrollHandle::new(),
        };
        if !start_demo && initial_route == TeldriveRoute::Login && app.api.has_session_cookies() {
            app.restore_persisted_session(cx);
        }
        app
    }

    pub fn apply_server_config(&mut self, cx: &mut Context<Self>) -> String {
        let raw_url = self.server_url_input.read(cx).value().trim().to_string();
        let server_url = if raw_url.is_empty() {
            "http://127.0.0.1:8080".to_string()
        } else {
            raw_url
        };
        self.api = self.api.with_server_url(server_url.clone());
        server_url
    }

    pub fn restore_persisted_session(&mut self, cx: &mut Context<Self>) {
        let api = self.api.clone();
        let qc_entity = self.query_client.clone();
        self.auth_checking = true;
        self.login_error = None;
        cx.spawn(async move |this, cx| {
            let result = gpui_tanstack::tokio_runtime()
                .spawn(async move {
                    api.call_with_refresh(|c| async move { c.get_current_user().await })
                        .await
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.auth_checking = false;
                match result {
                    Ok(Ok(profile)) => {
                        let who = profile
                            .display_name
                            .clone()
                            .or_else(|| profile.username.clone().map(|u| format!("@{u}")))
                            .unwrap_or_else(|| format!("User #{}", profile.user_id));
                        qc_entity.update(cx, |qc, cx| {
                            qc.set_query_data(queries::keys::me(), profile, cx);
                        });
                        app.demo_mode = false;
                        app.connection_status =
                            Some((true, format!("Connected as {who}").into()));
                        app.start_session_refresh_loop(cx);
                        app.navigate(TeldriveRoute::default(), true, cx);
                    }
                    _ => {
                        app.api.clear_cookies();
                        app.connection_status = None;
                        app.login_error =
                            Some("Saved session expired. Please sign in again.".into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn import_cookie_login(&mut self, cx: &mut Context<Self>) {
        let server_url = self.apply_server_config(cx);
        let raw = self.cookie_input.read(cx).value().trim().to_string();
        if let Err(err) = self.api.import_cookies(&raw) {
            self.login_error = Some(err.into());
            cx.notify();
            return;
        }
        self.login_pending = true;
        self.login_error = None;
        cx.notify();

        let api = self.api.clone();
        let qc_entity = self.query_client.clone();
        cx.spawn(async move |this, cx| {
            let result = gpui_tanstack::tokio_runtime()
                .spawn(async move {
                    api.call_with_refresh(|c| async move { c.get_current_user().await })
                        .await
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.login_pending = false;
                match result {
                    Ok(Ok(profile)) => {
                        let who = profile
                            .display_name
                            .clone()
                            .or_else(|| profile.username.clone().map(|u| format!("@{u}")))
                            .unwrap_or_else(|| format!("User #{}", profile.user_id));
                        qc_entity.update(cx, |qc, cx| {
                            qc.clear(cx);
                            qc.set_query_data(queries::keys::me(), profile, cx);
                        });
                        app.demo_mode = false;
                        app.connection_status =
                            Some((true, format!("Connected as {who}").into()));
                        app.set_toast(
                            format!("Signed in to {server_url} as {who} (session saved)"),
                            cx,
                        );
                        app.start_session_refresh_loop(cx);
                        app.navigate(TeldriveRoute::default(), true, cx);
                    }
                    Ok(Err(err)) => {
                        app.api.clear_cookies();
                        app.login_error = Some(
                            format!(
                                "Cookie verification failed ({}). Check your Server URL and cookies.",
                                err.message
                            )
                            .into(),
                        );
                    }
                    Err(join_err) => {
                        app.api.clear_cookies();
                        app.login_error =
                            Some(format!("Cookie verification task error: {join_err}").into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn refresh_session_now(&mut self, cx: &mut Context<Self>) {
        if !self.api.has_refresh_cookie() {
            self.set_toast("No refresh cookie available for this session", cx);
            return;
        }
        let api = self.api.clone();
        let toast_id = self.toast_loading("Refreshing session cookies…", cx);
        cx.spawn(async move |this, cx| {
            let res = gpui_tanstack::tokio_runtime()
                .spawn(async move { api.refresh_cookie_session().await })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(_)) => {
                        app.toast_show(
                            ToastOptions::new("Session cookies refreshed & saved")
                                .id(toast_id)
                                .success(),
                            cx,
                        );
                    }
                    Ok(Err(err)) => {
                        app.toast_show(
                            ToastOptions::new("Session refresh failed")
                                .id(toast_id)
                                .description(err.message)
                                .error(),
                            cx,
                        );
                    }
                    Err(e) => {
                        app.toast_show(
                            ToastOptions::new("Refresh task error")
                                .id(toast_id)
                                .description(e.to_string())
                                .error(),
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn start_session_refresh_loop(&mut self, cx: &mut Context<Self>) {
        if self.refresh_loop_active {
            return;
        }
        self.refresh_loop_active = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(600))
                    .await;
                let maybe_api = this
                    .update(cx, |app, cx| {
                        if !app.refresh_loop_active
                            || app.router.read(cx).current() == &TeldriveRoute::Login
                            || !app.api.has_refresh_cookie()
                        {
                            None
                        } else {
                            Some(app.api.clone())
                        }
                    })
                    .ok()
                    .flatten();
                let Some(api) = maybe_api else {
                    break;
                };
                let _ = gpui_tanstack::tokio_runtime()
                    .spawn(async move { api.refresh_cookie_session().await })
                    .await;
            }
            let _ = this.update(cx, |app, _| {
                app.refresh_loop_active = false;
            });
        })
        .detach();
    }

    pub fn logout(&mut self, cx: &mut Context<Self>) {
        let api = self.api.clone();
        self.refresh_loop_active = false;
        self.demo_mode = false;
        self.connection_status = None;
        self.login_error = None;
        self.reset_login_flow(cx);
        self.query_client.update(cx, |qc, cx| qc.clear(cx));
        self.navigate(TeldriveRoute::Login, true, cx);
        self.set_toast("Signed out", cx);
        cx.spawn(async move |_, _| {
            let _ = gpui_tanstack::tokio_runtime()
                .spawn(async move { api.logout_cookie_session().await })
                .await;
        })
        .detach();
    }

    pub fn connect_server(&mut self, navigate_to_files: bool, cx: &mut Context<Self>) {
        let server_url = self.apply_server_config(cx);
        let api = self.api.clone();
        self.demo_mode = false;
        self.connecting = true;
        self.connection_status = None;
        self.query_client.update(cx, |qc, cx| qc.clear(cx));
        let toast_id = self.toast_loading(format!("Connecting to {server_url}…"), cx);

        let qc_entity = self.query_client.clone();
        cx.spawn(async move |this, cx| {
            let result = gpui_tanstack::tokio_runtime()
                .spawn(async move {
                    api.call_with_refresh(|c| async move { c.get_current_user().await })
                        .await
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.connecting = false;
                match result {
                    Ok(Ok(profile)) => {
                        let who = profile
                            .display_name
                            .clone()
                            .or_else(|| profile.username.clone().map(|u| format!("@{u}")))
                            .unwrap_or_else(|| format!("User #{}", profile.user_id));
                        qc_entity.update(cx, |qc, cx| {
                            qc.set_query_data(queries::keys::me(), profile, cx);
                        });
                        app.connection_status =
                            Some((true, format!("Connected as {who}").into()));
                        app.toast_show(
                            ToastOptions::new(format!("Connected as {who}"))
                                .id(toast_id)
                                .description(server_url.clone())
                                .success(),
                            cx,
                        );
                        app.start_session_refresh_loop(cx);
                        if navigate_to_files {
                            app.navigate(TeldriveRoute::default(), true, cx);
                        } else {
                            let current = app.router.read(cx).current().clone();
                            let live_api = app.api.clone();
                            qc_entity.update(cx, |qc, cx| {
                                queries::preload_route(&current, qc, live_api, cx);
                            });
                        }
                    }
                    Ok(Err(err)) => {
                        app.connection_status = Some((false, err.message.clone().into()));
                        app.toast_show(
                            ToastOptions::new("Connection failed")
                                .id(toast_id)
                                .description(err.message)
                                .error(),
                            cx,
                        );
                    }
                    Err(join_err) => {
                        let msg = format!("Connection task error: {join_err}");
                        app.connection_status = Some((false, msg.clone().into()));
                        app.toast_show(
                            ToastOptions::new("Connection failed")
                                .id(toast_id)
                                .description(msg)
                                .error(),
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn close_all_menus(&mut self) {
        self.account_menu_open = false;
        self.sort_menu_open = false;
        self.upload_menu_open = false;
        self.search_filters_open = false;
        self.tasks_status_menu_open = false;
        self.tasks_queues_menu_open = false;
        self.mobile_sidebar_open = false;
    }

    pub fn reset_login_flow(&mut self, cx: &mut Context<Self>) {
        self.login_step = LoginStep::Phone;
        self.login_flow_id = None;
        self.login_pending = false;
        self.login_error = None;
        self.qr_flow_id = None;
        self.qr_url = None;
        self.qr_polling = false;
        cx.notify();
    }

    pub fn start_phone_login(&mut self, cx: &mut Context<Self>) {
        let _ = self.apply_server_config(cx);
        let phone = self.login_phone_input.read(cx).value().trim().to_string();
        if phone.is_empty() {
            self.login_error = Some("Enter your Telegram phone number in E.164 format.".into());
            cx.notify();
            return;
        }
        let parsed = match TelegramLoginStartRequestPhoneNumber::from_str(&phone) {
            Ok(p) => p,
            Err(e) => {
                self.login_error = Some(format!("Invalid phone number: {e}").into());
                cx.notify();
                return;
            }
        };
        self.login_pending = true;
        self.login_error = None;
        cx.notify();

        let api = self.api.clone();
        cx.spawn(async move |this, cx| {
            let res = gpui_tanstack::tokio_runtime()
                .spawn(async move {
                    let idem = Uuid::new_v4();
                    let body = TelegramLoginStartRequest {
                        phone_number: parsed,
                    };
                    api.client()
                        .telegram_login_start(&idem, &body)
                        .await
                        .map(|r| r.into_inner())
                        .map_err(|e| teldrive_api::ApiError::from_progenitor(e))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.login_pending = false;
                match res {
                    Ok(Ok(resp)) => {
                        app.login_flow_id = Some(resp.flow_id);
                        app.login_step = LoginStep::Code;
                        app.set_toast("Verification code sent via Telegram", cx);
                    }
                    Ok(Err(err)) => {
                        app.login_error = Some(err.message.into());
                    }
                    Err(e) => {
                        app.login_error = Some(format!("Login task error: {e}").into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn verify_phone_code(&mut self, cx: &mut Context<Self>) {
        let Some(flow_id) = self.login_flow_id else {
            self.login_error = Some("No active login flow. Start again.".into());
            cx.notify();
            return;
        };
        let code = self.login_code_input.read(cx).value().trim().to_string();
        let parsed = match TelegramCodeVerifyRequestCode::from_str(&code) {
            Ok(c) => c,
            Err(e) => {
                self.login_error = Some(format!("Invalid verification code: {e}").into());
                cx.notify();
                return;
            }
        };
        self.login_pending = true;
        self.login_error = None;
        cx.notify();

        let api = self.api.clone();
        cx.spawn(async move |this, cx| {
            let res = gpui_tanstack::tokio_runtime()
                .spawn(async move {
                    let idem = Uuid::new_v4();
                    let body = TelegramCodeVerifyRequest {
                        code: parsed,
                        flow_id,
                    };
                    api.client()
                        .cookie_telegram_login_verify_code(&idem, &body)
                        .await
                        .map(|r| r.into_inner())
                        .map_err(|e| teldrive_api::ApiError::from_progenitor(e))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.login_pending = false;
                match res {
                    Ok(Ok(_)) => {
                        app.demo_mode = false;
                        app.connect_server(true, cx);
                    }
                    Ok(Err(err)) => {
                        let lower = err.message.to_lowercase();
                        if lower.contains("password") || lower.contains("2fa") || err.status == Some(428) {
                            app.login_step = LoginStep::Password;
                            app.login_error = None;
                        } else {
                            app.login_error = Some(err.message.into());
                        }
                    }
                    Err(e) => {
                        app.login_error = Some(format!("Verify task error: {e}").into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn verify_phone_password(&mut self, cx: &mut Context<Self>) {
        let Some(flow_id) = self.login_flow_id else {
            self.login_error = Some("No active login flow. Start again.".into());
            cx.notify();
            return;
        };
        let pw = self.login_password_input.read(cx).value().to_string();
        let parsed = match TelegramPasswordVerifyRequestPassword::from_str(&pw) {
            Ok(p) => p,
            Err(e) => {
                self.login_error = Some(format!("Invalid password: {e}").into());
                cx.notify();
                return;
            }
        };
        self.login_pending = true;
        self.login_error = None;
        cx.notify();

        let api = self.api.clone();
        cx.spawn(async move |this, cx| {
            let res = gpui_tanstack::tokio_runtime()
                .spawn(async move {
                    let idem = Uuid::new_v4();
                    let body = TelegramPasswordVerifyRequest {
                        flow_id,
                        password: parsed,
                    };
                    api.client()
                        .cookie_telegram_login_verify_password(&idem, &body)
                        .await
                        .map(|r| r.into_inner())
                        .map_err(|e| teldrive_api::ApiError::from_progenitor(e))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.login_pending = false;
                match res {
                    Ok(Ok(_)) => {
                        app.demo_mode = false;
                        app.connect_server(true, cx);
                    }
                    Ok(Err(err)) => {
                        app.login_error = Some(err.message.into());
                    }
                    Err(e) => {
                        app.login_error = Some(format!("2FA task error: {e}").into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn start_qr_login(&mut self, cx: &mut Context<Self>) {
        let _ = self.apply_server_config(cx);
        self.login_pending = true;
        self.login_error = None;
        self.qr_polling = false;
        cx.notify();

        let api = self.api.clone();
        cx.spawn(async move |this, cx| {
            let res = gpui_tanstack::tokio_runtime()
                .spawn(async move {
                    let idem = Uuid::new_v4();
                    api.client()
                        .telegram_qr_login_start(&idem)
                        .await
                        .map(|r| r.into_inner())
                        .map_err(|e| teldrive_api::ApiError::from_progenitor(e))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.login_pending = false;
                match res {
                    Ok(Ok(resp)) => {
                        app.qr_flow_id = Some(resp.flow_id);
                        app.qr_url = resp.qr_url;
                        app.qr_polling = true;
                        app.poll_qr_login(resp.flow_id, cx);
                    }
                    Ok(Err(err)) => {
                        app.login_error = Some(err.message.into());
                    }
                    Err(e) => {
                        app.login_error = Some(format!("QR start error: {e}").into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn poll_qr_login(&mut self, flow_id: Uuid, cx: &mut Context<Self>) {
        let api = self.api.clone();
        cx.spawn(async move |this, cx| {
            for _ in 0..45 {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(2))
                    .await;
                let api_step = api.clone();
                let res = gpui_tanstack::tokio_runtime()
                    .spawn(async move {
                        let idem = Uuid::new_v4();
                        let body = TelegramQrLoginPollRequest { flow_id };
                        api_step
                            .client()
                            .cookie_telegram_qr_login_poll(&idem, &body)
                            .await
                            .map(|r| r.into_inner())
                            .map_err(|e| teldrive_api::ApiError::from_progenitor(e))
                    })
                    .await;
                let mut done = false;
                let _ = this.update(cx, |app, cx| {
                    if app.qr_flow_id != Some(flow_id) || !app.qr_polling {
                        done = true;
                        return;
                    }
                    match res {
                        Ok(Ok(sess)) if sess.authenticated => {
                            app.qr_polling = false;
                            app.demo_mode = false;
                            app.connect_server(true, cx);
                            done = true;
                        }
                        Ok(Err(err)) if err.status == Some(428) || err.message.to_lowercase().contains("password") => {
                            app.qr_polling = false;
                            app.login_flow_id = Some(flow_id);
                            app.login_method = LoginMethod::Phone;
                            app.login_step = LoginStep::Password;
                            done = true;
                        }
                        _ => {}
                    }
                    cx.notify();
                });
                if done {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn navigate(&mut self, route: TeldriveRoute, replace: bool, cx: &mut Context<Self>) {
        self.close_all_menus();
        self.router
            .update(cx, |r, cx| r.navigate(route, replace, cx));
    }

    pub fn preload_intent(&mut self, route: &TeldriveRoute, cx: &mut Context<Self>) {
        if self.demo_mode {
            return;
        }
        let target = route.clone();
        self.router
            .update(cx, |r, cx| r.schedule_intent_preload(target, cx));
    }

    #[allow(dead_code)]
    pub fn cancel_preload_intent(&mut self, cx: &mut Context<Self>) {
        self.router.update(cx, |r, _| r.cancel_intent_preload());
    }


    pub fn toast_show(&mut self, options: ToastOptions, cx: &mut Context<Self>) -> ToastId {
        self.toaster.update(cx, |t, cx| t.show(options, cx))
    }

    pub fn toast_success(&mut self, msg: impl Into<SharedString>, cx: &mut Context<Self>) -> ToastId {
        self.toaster.update(cx, |t, cx| t.success(msg, cx))
    }

    pub fn toast_error(&mut self, msg: impl Into<SharedString>, cx: &mut Context<Self>) -> ToastId {
        self.toaster.update(cx, |t, cx| t.error(msg, cx))
    }

    pub fn toast_info(&mut self, msg: impl Into<SharedString>, cx: &mut Context<Self>) -> ToastId {
        self.toaster.update(cx, |t, cx| t.info(msg, cx))
    }

    pub fn toast_warning(&mut self, msg: impl Into<SharedString>, cx: &mut Context<Self>) -> ToastId {
        self.toaster.update(cx, |t, cx| t.warning(msg, cx))
    }

    pub fn toast_loading(&mut self, msg: impl Into<SharedString>, cx: &mut Context<Self>) -> ToastId {
        self.toaster.update(cx, |t, cx| t.loading(msg, cx))
    }

    /// Convenience helper that routes to Sonner with semantic variant detection.
    pub fn set_toast(&mut self, msg: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text: SharedString = msg.into();
        let lower = text.to_lowercase();
        if lower.contains("failed")
            || lower.contains("error")
            || lower.contains("invalid")
            || lower.starts_with("enter a ")
            || lower.starts_with("paste at least")
        {
            self.toast_error(text, cx);
        } else if lower.contains("no refresh cookie") || lower.contains("stopped") {
            self.toast_warning(text, cx);
        } else if text.ends_with('…') || text.ends_with("...") {
            self.toast_info(text, cx);
        } else {
            self.toast_success(text, cx);
        }
    }

    /// Builds `<Toaster />` matching `teldrive/ui/src/main.tsx` (`ThemeToaster`).
    fn build_toaster(&self, is_dark: bool) -> Toaster {
        let mut toaster = Toaster::new(self.toaster.clone())
            .position(ToastPosition::BottomRight)
            .rich_colors(true)
            .close_button(true);
        if is_dark {
            // Exact `ThemeToaster` dark toastOptions style from `teldrive/ui/src/main.tsx`:
            // background: oklch(0.21 0.008 70 / 0.85), border: 1px solid oklch(0.95 0.02 70 / 0.1)
            let dark_bg = Oklch::new(0.21, 0.008, 70.0).with_alpha(0.92).to_hsla();
            let dark_border = Oklch::new(0.95, 0.02, 70.0).with_alpha(0.12).to_hsla();
            toaster = toaster.toast_bg(dark_bg).toast_border(dark_border);
        }
        toaster
    }

    pub fn toggle_select_entry(
        &mut self,
        id: String,
        name: String,
        kind: FileKind,
        cx: &mut Context<Self>,
    ) {
        if !self.selected_ids.remove(&id) {
            self.selected_ids.insert(id.clone());
            self.selected_files_meta.insert(id, (name, kind));
        } else {
            self.selected_files_meta.remove(&id);
        }
        cx.notify();
    }

    pub fn select_single_entry(
        &mut self,
        id: String,
        name: String,
        kind: FileKind,
        cx: &mut Context<Self>,
    ) {
        self.selected_ids.clear();
        self.selected_files_meta.clear();
        self.selected_ids.insert(id.clone());
        self.selected_files_meta.insert(id, (name, kind));
        cx.notify();
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.selected_ids.clear();
        self.selected_files_meta.clear();
        cx.notify();
    }

    pub fn set_clipboard(&mut self, mode: ClipboardMode, cx: &mut Context<Self>) {
        if self.selected_ids.is_empty() {
            return;
        }
        let ids: Vec<String> = self.selected_ids.iter().cloned().collect();
        let count = ids.len();
        self.clipboard = Some(FileClipboard { mode, ids });
        self.selected_ids.clear();
        self.selected_files_meta.clear();
        let verb = if mode == ClipboardMode::Cut {
            "Cut"
        } else {
            "Copied"
        };
        self.set_toast(format!("{verb} {count} item(s) to clipboard"), cx);
    }

    pub fn paste_clipboard(
        &mut self,
        target_path: &str,
        target_parent_id: Option<Uuid>,
        cx: &mut Context<Self>,
    ) {
        let Some(clip) = self.clipboard.take() else {
            return;
        };
        let uuids: Vec<Uuid> = clip
            .ids
            .iter()
            .filter_map(|s| Uuid::parse_str(s).ok())
            .collect();
        let count = uuids.len();
        let api = self.api.clone();
        let verb = if clip.mode == ClipboardMode::Cut {
            if !uuids.is_empty() {
                self.query_client.update(cx, |qc, cx| {
                    queries::mutate_bulk_move_files(qc, api, uuids, target_parent_id, cx);
                });
            }
            "Moved"
        } else {
            if !uuids.is_empty() {
                self.query_client.update(cx, |qc, cx| {
                    queries::mutate_copy_files(qc, api, uuids, target_parent_id, cx);
                });
            }
            "Copied"
        };
        self.set_toast(format!("{verb} {count} item(s) into {target_path}"), cx);
    }

    pub fn open_create_folder_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.modal_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        self.active_modal = Some(ActiveModal::CreateFolder);
        cx.notify();
    }

    pub fn open_rename_modal(
        &mut self,
        id: String,
        current_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.modal_input.update(cx, |input, cx| {
            input.set_value(current_name.clone(), window, cx);
        });
        self.active_modal = Some(ActiveModal::Rename { id, current_name });
        cx.notify();
    }

    pub fn open_share_modal(&mut self, id: String, name: String, cx: &mut Context<Self>) {
        self.active_modal = Some(ActiveModal::Share { id, name });
        cx.notify();
    }

    pub fn close_modal(&mut self, cx: &mut Context<Self>) {
        self.active_modal = None;
        cx.notify();
    }

    pub fn on_focus_search(&mut self, _: &FocusSearch, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.search_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub fn on_close_overlay(&mut self, _: &CloseOverlay, _: &mut Window, cx: &mut Context<Self>) {
        if self.active_modal.is_some() {
            self.active_modal = None;
        } else if self.mobile_sidebar_open
            || self.sort_menu_open
            || self.upload_menu_open
            || self.account_menu_open
            || self.tasks_status_menu_open
            || self.tasks_queues_menu_open
        {
            self.close_all_menus();
        } else if !self.selected_ids.is_empty() {
            self.selected_ids.clear();
        }
        cx.notify();
    }

    pub fn on_navigate_up(&mut self, _: &NavigateUp, _: &mut Window, cx: &mut Context<Self>) {
        if let TeldriveRoute::Files(mut search) = self.router.read(cx).current().clone() {
            if !search.recent && !search.bookmarked && search.path != "/" {
                search.path = parent_path(&search.path);
                self.navigate(TeldriveRoute::Files(search), false, cx);
            }
        }
    }
}

pub fn parent_path(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() || trimmed == "/" {
        return "/".to_string();
    }
    match trimmed.rfind('/') {
        Some(0) | None => "/".to_string(),
        Some(idx) => trimmed[..idx].to_string(),
    }
}

fn route_page_title(route: &TeldriveRoute) -> &'static str {
    match route {
        TeldriveRoute::Login => "Sign in",
        TeldriveRoute::Files(s) if s.recent => "Recent",
        TeldriveRoute::Files(s) if s.bookmarked => "Bookmarks",
        TeldriveRoute::Files(_) => "Files",
        TeldriveRoute::Search(_) => "Search",
        TeldriveRoute::Shared(_) => "Shared",
        TeldriveRoute::SharedWithMe(_) => "Shared with me",
        TeldriveRoute::Trash => "Trash",
        TeldriveRoute::Storage => "Storage",
        TeldriveRoute::Tasks(_) | TeldriveRoute::TaskDetail { .. } => "Tasks",
        TeldriveRoute::Settings(_) => "Settings",
    }
}

impl Render for TeldriveApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(target_os = "linux")]
        if self.wayland_handles.is_none() {
            use raw_window_handle::{
                HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
            };
            if let (Ok(dh), Ok(wh)) = (window.display_handle(), window.window_handle()) {
                if let (RawDisplayHandle::Wayland(wd), RawWindowHandle::Wayland(ww)) =
                    (dh.as_raw(), wh.as_raw())
                {
                    self.wayland_handles =
                        Some((wd.display.as_ptr() as usize, ww.surface.as_ptr() as usize));
                }
            }
        }

        if self.preview.is_none() && self.preview_owned_fullscreen {
            self.preview_owned_fullscreen = false;
            if window.is_fullscreen() {
                window.toggle_fullscreen();
            }
        }

        let video_gpu_active = self
            .preview
            .as_ref()
            .is_some_and(|p| p.video.uses_gpu_subsurface());
        let video_gpu_ready = self
            .preview
            .as_ref()
            .is_some_and(|p| p.video.is_gpu_surface_ready());
        window.set_background_appearance(if video_gpu_ready {
            gpui::WindowBackgroundAppearance::Transparent
        } else {
            gpui::WindowBackgroundAppearance::Opaque
        });

        if video_gpu_active {
            return preview::render_preview_overlay(self, window, cx)
                .unwrap_or_else(|| div().into_any_element());
        }

        let hero_theme = cx.hero_theme().clone();
        let c = &hero_theme.colors;
        let current_route = self.router.read(cx).current().clone();
        let is_dark = hero_theme.mode == ThemeMode::Dark;
        let sidebar_bg = theme::sidebar_bg(hero_theme.mode);
        let accent_soft_bg = theme::accent_tint_10(c.accent);
        let default_hover_bg = theme::default_hover_tint(c.default);
        let entity = cx.entity();

        let vw: f32 = window.viewport_size().width.into();
        let is_desktop = vw >= 1024.0;
        let is_md = vw >= 768.0;
        let is_sm = vw >= 640.0;
        if is_desktop && self.mobile_sidebar_open {
            self.mobile_sidebar_open = false;
        }
        let effective_collapsed = is_desktop && self.sidebar_collapsed;

        if current_route == TeldriveRoute::Login {
            return div()
                .track_focus(&self.focus_handle)
                .relative()
                .size_full()
                .font_family(FONT_SANS)
                .bg(c.background)
                .text_color(c.foreground)
                .child(views::render_active_route(self, window, cx))
                .child(self.build_toaster(is_dark))
                .into_any_element();
        }

        let me_api = self.api.clone();
        let me_profile = self
            .query_client
            .update(cx, |qc, cx| queries::ensure_me(qc, me_api, cx))
            .data;
        let me_photo = if !self.demo_mode && me_profile.is_some() {
            let photo_api = self.api.clone();
            self.query_client
                .update(cx, |qc, cx| queries::ensure_me_photo(qc, photo_api, cx))
                .data
                .and_then(|arc| (*arc).clone())
        } else {
            None
        };
        let can_manage_jobs = me_profile
            .as_ref()
            .map(|p| p.capabilities.iter().any(|cap| cap == "system.manageJobs"))
            .unwrap_or(true);

        // Semantic Gravity UI sidebar icons (distinct per section).
        let mut nav_items: Vec<(&str, &'static str, &str, TeldriveRoute)> = vec![
            (
                "nav-files",
                icons::FOLDER,
                "Files",
                TeldriveRoute::Files(FilesSearch::default()),
            ),
            (
                "nav-recent",
                icons::CLOCK,
                "Recent",
                TeldriveRoute::Files(FilesSearch::recent()),
            ),
            (
                "nav-bookmarks",
                icons::BOOKMARK,
                "Bookmarks",
                TeldriveRoute::Files(FilesSearch::bookmarked()),
            ),
            (
                "nav-shared",
                icons::LINK,
                "Shared",
                TeldriveRoute::Shared(SharedBrowseParams::default()),
            ),
            (
                "nav-swm",
                icons::PERSON,
                "Shared with me",
                TeldriveRoute::SharedWithMe(SharedBrowseParams::default()),
            ),
            ("nav-storage", icons::DATABASE, "Storage", TeldriveRoute::Storage),
        ];
        if can_manage_jobs {
            nav_items.push((
                "nav-tasks",
                icons::LIST_UL,
                "Tasks",
                TeldriveRoute::Tasks(TaskSearch::default()),
            ));
        }
        nav_items.push(("nav-trash", icons::TRASH_BIN, "Trash", TeldriveRoute::Trash));

        let sidebar_width = if !is_desktop {
            px(280.0)
        } else if effective_collapsed {
            px(64.0)
        } else {
            px(240.0)
        };

        let mut nav_list = div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .px(px(12.0))
            .py(px(16.0));

        for (id, icon_path, label, target) in nav_items {
            let active = match (&current_route, &target) {
                (TeldriveRoute::Files(a), TeldriveRoute::Files(b)) => {
                    a.recent == b.recent && a.bookmarked == b.bookmarked
                }
                (TeldriveRoute::Shared(_), TeldriveRoute::Shared(_)) => true,
                (TeldriveRoute::SharedWithMe(_), TeldriveRoute::SharedWithMe(_)) => true,
                (TeldriveRoute::Tasks(_), TeldriveRoute::Tasks(_))
                | (TeldriveRoute::TaskDetail { .. }, TeldriveRoute::Tasks(_)) => true,
                (a, b) => a == b,
            };

            let icon_color = if active { c.accent } else { c.muted };

            let mut item = div()
                .id(SharedString::from(id))
                .h(px(40.0))
                .w_full()
                .rounded_full()
                .px(px(12.0))
                .flex()
                .flex_row()
                .items_center()
                .when(effective_collapsed, |d| d.justify_center())
                .when(!effective_collapsed, |d| d.gap(px(12.0)))
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .when(active, |d| d.bg(accent_soft_bg).text_color(c.accent))
                .when(!active, |d| {
                    let fg = c.foreground;
                    d.text_color(c.muted)
                        .hover(move |s| s.bg(default_hover_bg).text_color(fg))
                })
                .on_hover({
                    let entity = entity.clone();
                    let preload_target = target.clone();
                    move |hovered, _, cx| {
                        if *hovered {
                            entity.update(cx, |this, cx| {
                                this.preload_intent(&preload_target, cx);
                            });
                        }
                    }
                })
                .on_click({
                    let entity = entity.clone();
                    let nav_target = target.clone();
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            this.navigate(nav_target.clone(), false, cx);
                        });
                    }
                })
                .child(icon_svg(icon_path, 16.0, icon_color));

            if !effective_collapsed {
                item = item.child(div().truncate().child(label));
            }

            nav_list = nav_list.child(item);
        }

        // Brand header: h-16 (64px), 36x36 rounded-xl bg-accent badge + Teldrive + TELEGRAM DRIVE
        let brand_header = div()
            .h(px(64.0))
            .flex_shrink_0()
            .px(px(16.0))
            .flex()
            .flex_row()
            .items_center()
            .when(effective_collapsed, |d| d.justify_center())
            .when(!effective_collapsed, |d| d.gap(px(12.0)))
            .child(
                div()
                    .size(px(36.0))
                    .flex_shrink_0()
                    .rounded(px(12.0))
                    .bg(c.accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon_svg(icons::LAYERS, 18.0, c.accent_foreground)),
            )
            .when(!effective_collapsed, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(16.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c.foreground)
                                .child("Teldrive"),
                        )
                        .child(
                            div()
                                .text_size(px(10.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c.muted)
                                .child("TELEGRAM DRIVE"),
                        ),
                )
            });

        // Bottom account section matching `__root.tsx` Dropdown trigger
        let account_footer = div()
            .relative()
            .border_t_1()
            .border_color(c.border)
            .px(px(12.0))
            .py(px(12.0))
            .when(self.account_menu_open, |d| {
                d.child(
                    gpui::deferred(
                        div()
                            .absolute()
                            .left(px(12.0))
                            .bottom(px(74.0))
                            .child(
                                PopoverCard::new()
                                    .w(px(236.0))
                                    .p(px(6.0))
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .id("account-menu-settings")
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
                                        .hover(move |s| s.bg(default_hover_bg))
                                        .on_click({
                                            let entity = entity.clone();
                                            move |_, _, cx| {
                                                entity.update(cx, |this, cx| {
                                                    this.navigate(
                                                        TeldriveRoute::Settings(
                                                            SettingsTab::Overview,
                                                        ),
                                                        false,
                                                        cx,
                                                    );
                                                });
                                            }
                                        })
                                        .child(icon_svg(icons::GEAR, 15.0, c.muted))
                                        .child("Settings"),
                                )
                                .child(
                                    div()
                                        .id("account-menu-logout")
                                        .h(px(34.0))
                                        .px(px(10.0))
                                        .rounded(px(8.0))
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.0))
                                        .text_size(px(13.0))
                                        .text_color(c.danger)
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(default_hover_bg))
                                        .on_click({
                                            let entity = entity.clone();
                                            move |_, _, cx| {
                                                entity.update(cx, |this, cx| {
                                                    this.logout(cx);
                                                });
                                            }
                                        })
                                        .child(icon_svg(
                                            icons::ARROW_RIGHT_FROM_SQUARE,
                                            15.0,
                                            c.danger,
                                        ))
                                        .child("Log out"),
                                ),
                            ),
                    )
                    .with_priority(30),
                )
            })
            .child(
                div()
                    .id("account-trigger")
                    .h(px(56.0))
                    .w_full()
                    .rounded(px(12.0))
                    .px(px(8.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .when(effective_collapsed, |d| d.justify_center())
                    .when(!effective_collapsed, |d| d.gap(px(12.0)))
                    .cursor_pointer()
                    .hover(move |s| s.bg(default_hover_bg))
                    .on_click({
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                this.account_menu_open = !this.account_menu_open;
                                cx.notify();
                            });
                        }
                    })
                    .child({
                        let display_name = me_profile
                            .as_ref()
                            .and_then(|p| p.display_name.clone())
                            .or_else(|| me_profile.as_ref().and_then(|p| p.username.clone()))
                            .unwrap_or_else(|| "Account".to_string());
                        let initials: String = display_name
                            .split_whitespace()
                            .filter_map(|w| w.chars().next())
                            .take(2)
                            .collect::<String>()
                            .to_uppercase();
                        Avatar::new(if initials.is_empty() {
                            "TD".to_string()
                        } else {
                            initials
                        })
                        .image(me_photo.clone())
                    })
                    .when(!effective_collapsed, |d| {
                        let display_name = me_profile
                            .as_ref()
                            .and_then(|p| p.display_name.clone())
                            .or_else(|| me_profile.as_ref().and_then(|p| p.username.clone()))
                            .unwrap_or_else(|| "Signed in".to_string());
                        let handle = me_profile
                            .as_ref()
                            .and_then(|p| p.username.as_ref().map(|u| format!("@{u}")))
                            .unwrap_or_else(|| {
                                me_profile
                                    .as_ref()
                                    .map(|p| format!("ID {}", p.user_id))
                                    .unwrap_or_else(|| "Not connected".to_string())
                            });
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(14.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c.foreground)
                                        .truncate()
                                        .child(display_name),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(c.muted)
                                        .truncate()
                                        .child(handle),
                                ),
                        )
                    }),
            )
            .when(!effective_collapsed, |d| {
                d.child(
                    div()
                        .mt(px(6.0))
                        .px(px(8.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .text_size(px(11.0))
                        .text_color(c.muted)
                        .child("Teldrive Desktop")
                        .child("v2.0"),
                )
            });

        let sidebar = div()
            .w(sidebar_width)
            .h_full()
            .flex_shrink_0()
            .bg(sidebar_bg)
            .border_r_1()
            .border_color(c.border)
            .flex()
            .flex_col()
            .child(brand_header)
            .child(div().px(px(12.0)).child(Separator::horizontal()))
            .child(nav_list)
            .child(account_footer);

        // Desktop persistent sidebar (`>= 1024px`) vs Mobile slide-over drawer (`< 1024px`)
        // matching `teldrive/ui/src/routes/__root.tsx`
        let (desktop_sidebar_opt, mobile_drawer) = if is_desktop {
            (Some(sidebar), None)
        } else if self.mobile_sidebar_open {
            let entity = entity.clone();
            let close_entity = entity.clone();
            let backdrop_color = c.backdrop;
            let muted_color = c.muted;
            let drawer = gpui::deferred(
                div()
                    .id("mobile-sidebar-backdrop")
                    .occlude()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .bg(backdrop_color)
                    .flex()
                    .flex_row()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            this.mobile_sidebar_open = false;
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .id("mobile-sidebar-panel")
                            .relative()
                            .h_full()
                            .occlude()
                            .shadow(hero_theme.shadows.overlay.clone())
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(sidebar)
                            .child(
                                div()
                                    .id("mobile-sidebar-close")
                                    .absolute()
                                    .top(px(14.0))
                                    .right(px(12.0))
                                    .size(px(36.0))
                                    .rounded(px(12.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(default_hover_bg))
                                    .on_click(move |_, _, cx| {
                                        close_entity.update(cx, |this, cx| {
                                            this.mobile_sidebar_open = false;
                                            cx.notify();
                                        });
                                    })
                                    .child(icon_svg(icons::XMARK, 16.0, muted_color)),
                            ),
                    ),
            )
            .with_priority(40);
            (None, Some(drawer))
        } else {
            (None, None)
        };

        // TopBar: exact h-16 (64px) responsive header from `__root.tsx`
        let topbar = div()
            .h(px(64.0))
            .flex_shrink_0()
            .px(if is_sm { px(20.0) } else { px(12.0) })
            .bg(c.background)
            .border_b_1()
            .border_color(c.border)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.0))
            .child(
                div()
                    .id("btn-collapse-sidebar")
                    .size(px(36.0))
                    .flex_shrink_0()
                    .rounded(px(12.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(default_hover_bg))
                    .on_click({
                        let entity = entity.clone();
                        move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                if is_desktop {
                                    this.sidebar_collapsed = !this.sidebar_collapsed;
                                } else {
                                    this.mobile_sidebar_open = !this.mobile_sidebar_open;
                                }
                                cx.notify();
                            });
                        }
                    })
                    .child(icon_svg(
                        if !is_desktop {
                            icons::BARS
                        } else if self.sidebar_collapsed {
                            icons::CHEVRON_RIGHT
                        } else {
                            icons::CHEVRON_LEFT
                        },
                        16.0,
                        c.muted,
                    )),
            )
            .when(is_md, |bar| {
                bar.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c.foreground)
                        .truncate()
                        .child(route_page_title(&current_route)),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(is_md, |d| d.max_w(px(420.0)))
                    .child({
                        let mut inp = Input::new(&self.search_input)
                            .secondary()
                            .prefix(icon_svg(icons::MAGNIFIER, 15.0, c.muted));
                        if is_md {
                            inp = inp.suffix(Kbd::new("Ctrl K").text_size(px(11.0)).h(px(22.0)));
                        }
                        inp
                    }),
            )
            .child(
                div()
                    .id("btn-theme-toggle")
                    .size(px(36.0))
                    .flex_shrink_0()
                    .rounded(px(12.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(default_hover_bg))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let next_dark = !is_dark;
                        let next_choice = if next_dark {
                            ThemeChoice::Dark
                        } else {
                            ThemeChoice::Light
                        };
                        theme::apply_teldrive_theme(next_dark, cx);
                        this.pref_theme_choice = next_choice;
                        prefs::save_theme(next_choice);
                        cx.notify();
                    }))
                    .child(icon_svg(
                        if is_dark { icons::SUN } else { icons::MOON },
                        16.0,
                        c.muted,
                    )),
            );

        let is_full_height_route = matches!(
            current_route,
            TeldriveRoute::Files(_)
                | TeldriveRoute::Search(_)
                | TeldriveRoute::Shared(_)
                | TeldriveRoute::SharedWithMe(_)
        );

        let outlet_px = if is_desktop {
            px(28.0)
        } else if is_sm {
            px(20.0)
        } else {
            px(12.0)
        };
        let outlet_py = if is_desktop {
            px(24.0)
        } else if is_sm {
            px(20.0)
        } else {
            px(16.0)
        };

        let main_outlet = if is_full_height_route {
            div()
                .id("main-scroll-outlet")
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_col()
                .overflow_hidden()
                .px(outlet_px)
                .py(outlet_py)
                .child(views::render_active_route(self, window, cx))
                .into_any_element()
        } else {
            div()
                .relative()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .child(
                    div()
                        .id("main-scroll-outlet")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.main_outlet_scroll)
                        .px(outlet_px)
                        .py(outlet_py)
                        .child(views::render_active_route(self, window, cx)),
                )
                .child(Scrollbar::vertical(&self.main_outlet_scroll).mode(ScrollbarMode::Always))
                .into_any_element()
        };

        // Floating FileSelectionToolbar (bottom center) matching `file-selection-toolbar.tsx`
        let selection_toolbar = (!self.selected_ids.is_empty()).then(|| {
            let count = self.selected_ids.len();
            let single_id = if count == 1 {
                self.selected_ids.iter().next().cloned()
            } else {
                None
            };
            let single_name = single_id
                .as_ref()
                .and_then(|id| self.selected_files_meta.get(id).map(|(n, _)| n.clone()))
                .unwrap_or_else(|| "Item".to_string());
            let selected_vec: Vec<String> = self.selected_ids.iter().cloned().collect();
            let has_file_selected = selected_vec.iter().any(|id| {
                self.selected_files_meta
                    .get(id)
                    .map(|(_, k)| *k == teldrive_api::types::FileKind::File)
                    .unwrap_or(true)
            });
            let is_bookmarks_view =
                matches!(&current_route, TeldriveRoute::Files(s) if s.bookmarked);

            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(16.0))
                .flex()
                .justify_center()
                .px(px(16.0))
                .child(
                    div()
                        .occlude()
                        .rounded_full()
                        .border_1()
                        .border_color(c.border)
                        .bg(c.surface)
                        .shadow(hero_theme.shadows.overlay.clone())
                        .p(px(6.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .rounded_full()
                                .bg(accent_soft_bg)
                                .px(px(12.0))
                                .py(px(6.0))
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c.accent)
                                .child(format!("{count} selected")),
                        )
                        .child(toolbar_icon_btn(
                            "sel-cut",
                            icons::SCISSORS,
                            c.foreground,
                            default_hover_bg,
                            {
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        this.set_clipboard(ClipboardMode::Cut, cx);
                                    });
                                }
                            },
                        ))
                        .child(toolbar_icon_btn(
                            "sel-copy",
                            icons::COPY,
                            c.foreground,
                            default_hover_bg,
                            {
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        this.set_clipboard(ClipboardMode::Copy, cx);
                                    });
                                }
                            },
                        ))
                        .child(toolbar_icon_btn(
                            "sel-bookmark",
                            icons::BOOKMARK,
                            if is_bookmarks_view { c.accent } else { c.foreground },
                            default_hover_bg,
                            {
                                let entity = entity.clone();
                                let ids = selected_vec.clone();
                                let add = !is_bookmarks_view;
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        let uuids: Vec<uuid::Uuid> = ids
                                            .iter()
                                            .filter_map(|s| uuid::Uuid::parse_str(s).ok())
                                            .collect();
                                        let n = uuids.len();
                                        if !this.demo_mode && !uuids.is_empty() {
                                            let api = this.api.clone();
                                            this.query_client.update(cx, |qc, cx| {
                                                queries::mutate_bookmark_many(qc, api, uuids, add, cx);
                                            });
                                        }
                                        this.selected_ids.clear();
                                        this.selected_files_meta.clear();
                                        let verb = if add { "Bookmarked" } else { "Removed bookmark from" };
                                        this.set_toast(format!("{verb} {n} item(s)"), cx);
                                    });
                                }
                            },
                        ))
                        .when_some(single_id.clone(), |row, id| {
                            let entity_r = entity.clone();
                            let entity_s = entity.clone();
                            let id_s = id.clone();
                            let name_r = single_name.clone();
                            let name_s = single_name.clone();
                            row.child(toolbar_icon_btn(
                                "sel-rename",
                                icons::PENCIL,
                                c.foreground,
                                default_hover_bg,
                                move |_, window, cx| {
                                    entity_r.update(cx, |this, cx| {
                                        this.open_rename_modal(
                                            id.clone(),
                                            name_r.clone(),
                                            window,
                                            cx,
                                        );
                                    });
                                },
                            ))
                            .child(toolbar_icon_btn(
                                "sel-share",
                                icons::LINK,
                                c.foreground,
                                default_hover_bg,
                                move |_, _, cx| {
                                    entity_s.update(cx, |this, cx| {
                                        this.open_share_modal(
                                            id_s.clone(),
                                            name_s.clone(),
                                            cx,
                                        );
                                    });
                                },
                            ))
                        })
                        .when(has_file_selected, |row| {
                            let entity_links = entity.clone();
                            let entity_dl = entity.clone();
                            let ids_links = selected_vec.clone();
                            row.child(toolbar_icon_btn(
                                "sel-copy-links",
                                icons::COPY_ARROW_RIGHT,
                                c.foreground,
                                default_hover_bg,
                                move |_, _, cx| {
                                    entity_links.update(cx, |this, cx| {
                                        let base = this.api.base_url().trim_end_matches('/').to_string();
                                        let links: Vec<String> = ids_links
                                            .iter()
                                            .filter(|id| {
                                                this.selected_files_meta
                                                    .get(*id)
                                                    .map(|(_, k)| *k == teldrive_api::types::FileKind::File)
                                                    .unwrap_or(true)
                                            })
                                            .map(|id| format!("{base}/v1/files/{id}/download"))
                                            .collect();
                                        let n = links.len();
                                        if n > 0 {
                                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                                links.join("\n"),
                                            ));
                                            this.set_toast(
                                                format!("Copied {n} download link(s) to clipboard"),
                                                cx,
                                            );
                                        }
                                    });
                                },
                            ))
                            .child(toolbar_icon_btn(
                                "sel-download",
                                icons::ARROW_DOWN_TO_LINE,
                                c.foreground,
                                default_hover_bg,
                                move |_, _, cx| {
                                    entity_dl.update(cx, |this, cx| {
                                        this.set_toast("Download queued", cx);
                                    });
                                },
                            ))
                        })
                        .child(toolbar_icon_btn(
                            "sel-trash",
                            icons::TRASH_BIN,
                            c.danger,
                            default_hover_bg,
                            {
                                let entity = entity.clone();
                                let ids = selected_vec.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        this.active_modal =
                                            Some(ActiveModal::ConfirmTrash { ids: ids.clone() });
                                        cx.notify();
                                    });
                                }
                            },
                        ))
                        .child(toolbar_icon_btn(
                            "sel-clear",
                            icons::XMARK,
                            c.muted,
                            default_hover_bg,
                            {
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| this.clear_selection(cx));
                                }
                            },
                        )),
                )
        });

        // Floating Clipboard Paste bar (when clipboard has Cut/Copy items and no active selection)
        let clipboard_bar = (self.selected_ids.is_empty())
            .then(|| self.clipboard.clone())
            .flatten()
            .map(|clip| {
                let (target_path, target_parent_id) = match &current_route {
                    TeldriveRoute::Files(s) => (s.path.clone(), s.parent_id),
                    _ => ("/".to_string(), None),
                };
                let verb = if clip.mode == ClipboardMode::Cut {
                    "Cut"
                } else {
                    "Copied"
                };
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(16.0))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .occlude()
                            .rounded_full()
                            .border_1()
                            .border_color(c.border)
                            .bg(c.surface)
                            .shadow(hero_theme.shadows.overlay.clone())
                            .px(px(14.0))
                            .py(px(8.0))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c.foreground)
                                    .child(format!("{verb} {} item(s)", clip.ids.len())),
                            )
                            .child(
                                Button::new("clip-paste")
                                    .label("Paste here")
                                    .primary()
                                    .with_size(HeroSize::Sm)
                                    .on_click({
                                        let entity = entity.clone();
                                        let tp = target_path.clone();
                                        move |_, _, cx| {
                                            entity.update(cx, |this, cx| {
                                                this.paste_clipboard(&tp, target_parent_id, cx);
                                            });
                                        }
                                    }),
                            )
                            .child(
                                Button::new("clip-cancel")
                                    .label("Cancel")
                                    .ghost()
                                    .with_size(HeroSize::Sm)
                                    .on_click({
                                        let entity = entity.clone();
                                        move |_, _, cx| {
                                            entity.update(cx, |this, cx| {
                                                this.clipboard = None;
                                                cx.notify();
                                            });
                                        }
                                    }),
                            ),
                    )
            });

        // Active HeroUI Modal overlay (Create Folder, Rename, Share, Confirm Trash/Empty)
        let modal_el = self.active_modal.clone().map(|modal| match modal {
            ActiveModal::CreateFolder => Modal::new("New folder")
                .description("Create a new folder in the current directory.")
                .on_close({
                    let entity = entity.clone();
                    move |_, _, cx| entity.update(cx, |this, cx| this.close_modal(cx))
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(Label::new("Folder name"))
                        .child(Input::new(&self.modal_input).secondary()),
                )
                .footer_child(
                    Button::new("modal-cancel")
                        .label("Cancel")
                        .ghost()
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| entity.update(cx, |this, cx| this.close_modal(cx))
                        }),
                )
                .footer_child(
                    Button::new("modal-create-folder")
                        .label("Create")
                        .primary()
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    let name = this.modal_input.read(cx).value().trim().to_string();
                                    if !name.is_empty() {
                                        let parent_id = match this.router.read(cx).current() {
                                            TeldriveRoute::Files(s) => s.parent_id,
                                            _ => None,
                                        };
                                        if !this.demo_mode {
                                            let api = this.api.clone();
                                            let folder_name = name.clone();
                                            this.query_client.update(cx, |qc, cx| {
                                                queries::mutate_create_folder(
                                                    qc,
                                                    api,
                                                    folder_name,
                                                    parent_id,
                                                    cx,
                                                );
                                            });
                                        }
                                        this.active_modal = None;
                                        this.set_toast(format!("Created folder \"{name}\""), cx);
                                    }
                                });
                            }
                        }),
                )
                .into_any_element(),

            ActiveModal::Rename { id, current_name } => Modal::new("Rename item")
                .description(format!("Rename \"{current_name}\""))
                .on_close({
                    let entity = entity.clone();
                    move |_, _, cx| entity.update(cx, |this, cx| this.close_modal(cx))
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(Label::new("New name"))
                        .child(Input::new(&self.modal_input).secondary()),
                )
                .footer_child(
                    Button::new("modal-cancel")
                        .label("Cancel")
                        .ghost()
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| entity.update(cx, |this, cx| this.close_modal(cx))
                        }),
                )
                .footer_child(
                    Button::new("modal-rename-save")
                        .label("Save")
                        .primary()
                        .on_click({
                            let entity = entity.clone();
                            let id_str = id.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    let name = this.modal_input.read(cx).value().trim().to_string();
                                    if !name.is_empty() {
                                        if !this.demo_mode {
                                            if let Ok(uuid) = uuid::Uuid::parse_str(&id_str) {
                                                let api = this.api.clone();
                                                let new_name = name.clone();
                                                this.query_client.update(cx, |qc, cx| {
                                                    queries::mutate_rename_file(
                                                        qc, api, uuid, new_name, cx,
                                                    );
                                                });
                                            }
                                        }
                                        this.active_modal = None;
                                        this.selected_ids.clear();
                                        this.selected_files_meta.clear();
                                        this.set_toast(format!("Renamed to \"{name}\""), cx);
                                    }
                                });
                            }
                        }),
                )
                .into_any_element(),

            ActiveModal::Share { id, name } => {
                let share_public = self.share_public;
                let pw_enabled = self.share_password_enabled;
                let file_uuid = uuid::Uuid::parse_str(&id).ok();
                let shares_snap = file_uuid.map(|fid| {
                    let api = self.api.clone();
                    self.query_client
                        .update(cx, |qc, cx| queries::ensure_file_shares(qc, api, fid, cx))
                });
                let existing_share = shares_snap
                    .as_ref()
                    .and_then(|s| s.data.as_ref())
                    .and_then(|list| list.items.first().cloned());
                let active_url = existing_share
                    .as_ref()
                    .and_then(|s| {
                        let base = self.api.base_url().trim_end_matches('/');
                        Some(format!("{base}/share/{}", s.id))
                    })
                    .or_else(|| self.share_created_url.clone());

                Modal::new(format!("Share \"{name}\""))
                    .description("Manage public link access, password protection, and revocation.")
                    .on_close({
                        let entity = entity.clone();
                        move |_, _, cx| entity.update(cx, |this, cx| this.close_modal(cx))
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(14.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.0))
                                            .child(Label::new("Public share link"))
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(c.muted)
                                                    .child("Anyone with the link can view or download"),
                                            ),
                                    )
                                    .child(
                                        Switch::new("share-public-switch")
                                            .checked(share_public)
                                            .on_change({
                                                let entity = entity.clone();
                                                move |checked, _, cx| {
                                                    let checked = *checked;
                                                    entity.update(cx, |this, cx| {
                                                        this.share_public = checked;
                                                        cx.notify();
                                                    });
                                                }
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.0))
                                    .child(
                                        Checkbox::new("share-pw-chk")
                                            .checked(pw_enabled)
                                            .label("Protect with password")
                                            .on_change({
                                                let entity = entity.clone();
                                                move |checked, _, cx| {
                                                    let checked = matches!(
                                                        *checked,
                                                        heroui_components::CheckboxState::Checked
                                                    );
                                                    entity.update(cx, |this, cx| {
                                                        this.share_password_enabled = checked;
                                                        cx.notify();
                                                    });
                                                }
                                            }),
                                    )
                                    .when(pw_enabled, |d| {
                                        d.child(Input::new(&self.share_password_input).secondary())
                                    }),
                            )
                            .when_some(active_url.clone(), |d, url| {
                                let existing_id = existing_share.as_ref().map(|s| s.id);
                                d.child(
                                    div()
                                        .p(px(10.0))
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
                                                .text_size(px(12.0))
                                                .text_color(c.foreground)
                                                .truncate()
                                                .child(url),
                                        )
                                        .when_some(existing_id, |row, share_id| {
                                            let entity_rev = entity.clone();
                                            row.child(
                                                Button::new("modal-share-revoke")
                                                    .label("Revoke")
                                                    .danger_soft()
                                                    .with_size(HeroSize::Sm)
                                                    .on_click(move |_, _, cx| {
                                                        entity_rev.update(cx, |this, cx| {
                                                            if !this.demo_mode {
                                                                let api = this.api.clone();
                                                                this.query_client.update(cx, |qc, cx| {
                                                                    queries::mutate_revoke_share(
                                                                        qc, api, share_id, cx,
                                                                    );
                                                                });
                                                            }
                                                            this.share_created_url = None;
                                                            this.set_toast("Share link revoked", cx);
                                                        });
                                                    }),
                                            )
                                        }),
                                )
                            }),
                    )
                    .footer_child(
                        Button::new("modal-share-close")
                            .label("Done")
                            .ghost()
                            .on_click({
                                let entity = entity.clone();
                                move |_, _, cx| entity.update(cx, |this, cx| this.close_modal(cx))
                            }),
                    )
                    .footer_child(
                        Button::new("modal-share-copy")
                            .label(if active_url.is_some() {
                                "Copy link"
                            } else {
                                "Create & copy link"
                            })
                            .primary()
                            .on_click({
                                let entity = entity.clone();
                                let existing_url = active_url.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        if let Some(ref url) = existing_url {
                                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                                url.clone(),
                                            ));
                                            this.active_modal = None;
                                            this.set_toast("Share link copied to clipboard", cx);
                                        } else if let Some(fid) = file_uuid {
                                            if this.demo_mode {
                                                let demo_url = format!(
                                                    "{}/share/{fid}",
                                                    this.api.base_url().trim_end_matches('/')
                                                );
                                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                                    demo_url.clone(),
                                                ));
                                                this.share_created_url = Some(demo_url);
                                                this.set_toast("Share link created & copied", cx);
                                            } else {
                                                let api = this.api.clone();
                                                let password = if this.share_password_enabled {
                                                    let pw = this
                                                        .share_password_input
                                                        .read(cx)
                                                        .value()
                                                        .trim()
                                                        .to_string();
                                                    if pw.is_empty() { None } else { Some(pw) }
                                                } else {
                                                    None
                                                };
                                                this.query_client.update(cx, |qc, cx| {
                                                    queries::mutate_create_share(
                                                        qc,
                                                        api,
                                                        fid,
                                                        this.share_permission,
                                                        password,
                                                        (this.share_expiry_days > 0)
                                                            .then_some(this.share_expiry_days as u32),
                                                        cx,
                                                    );
                                                });
                                                this.set_toast("Creating share link…", cx);
                                            }
                                        }
                                    });
                                }
                            }),
                    )
                    .into_any_element()
            }

            ActiveModal::ConfirmTrash { ids } => Modal::new("Move to trash?")
                .description(format!(
                    "Move {} selected item(s) to trash? You can restore them within 30 days.",
                    ids.len()
                ))
                .on_close({
                    let entity = entity.clone();
                    move |_, _, cx| entity.update(cx, |this, cx| this.close_modal(cx))
                })
                .footer_child(
                    Button::new("modal-cancel")
                        .label("Cancel")
                        .ghost()
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| entity.update(cx, |this, cx| this.close_modal(cx))
                        }),
                )
                .footer_child(
                    Button::new("modal-confirm-trash")
                        .label("Move to trash")
                        .danger()
                        .on_click({
                            let entity = entity.clone();
                            let ids_vec = ids.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    let uuids: Vec<uuid::Uuid> = ids_vec
                                        .iter()
                                        .filter_map(|s| uuid::Uuid::parse_str(s).ok())
                                        .collect();
                                    let n = ids_vec.len();
                                    if !this.demo_mode && !uuids.is_empty() {
                                        let api = this.api.clone();
                                        this.query_client.update(cx, |qc, cx| {
                                            queries::mutate_bulk_trash_files(qc, api, uuids, cx);
                                        });
                                    }
                                    this.active_modal = None;
                                    this.selected_ids.clear();
                                    this.selected_files_meta.clear();
                                    this.set_toast(format!("Moved {n} item(s) to trash"), cx);
                                });
                            }
                        }),
                )
                .into_any_element(),

            ActiveModal::ConfirmPurge { id, name } => Modal::new("Delete forever?")
                .description(format!(
                    "Permanently delete \"{name}\"? This action cannot be undone."
                ))
                .on_close({
                    let entity = entity.clone();
                    move |_, _, cx| entity.update(cx, |this, cx| this.close_modal(cx))
                })
                .footer_child(
                    Button::new("modal-cancel")
                        .label("Cancel")
                        .ghost()
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| entity.update(cx, |this, cx| this.close_modal(cx))
                        }),
                )
                .footer_child(
                    Button::new("modal-confirm-purge")
                        .label("Delete forever")
                        .danger()
                        .on_click({
                            let entity = entity.clone();
                            let fname = name.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    if !this.demo_mode {
                                        let api = this.api.clone();
                                        this.query_client.update(cx, |qc, cx| {
                                            queries::mutate_purge_file(qc, api, id, cx);
                                        });
                                    }
                                    this.active_modal = None;
                                    this.set_toast(format!("Permanently deleted \"{fname}\""), cx);
                                });
                            }
                        }),
                )
                .into_any_element(),

            ActiveModal::ConfirmEmptyTrash => Modal::new("Empty trash?")
                .description("Permanently delete all trashed items? This action cannot be undone.")
                .on_close({
                    let entity = entity.clone();
                    move |_, _, cx| entity.update(cx, |this, cx| this.close_modal(cx))
                })
                .footer_child(
                    Button::new("modal-cancel")
                        .label("Cancel")
                        .ghost()
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| entity.update(cx, |this, cx| this.close_modal(cx))
                        }),
                )
                .footer_child(
                    Button::new("modal-confirm-empty")
                        .label("Empty trash")
                        .danger()
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    let api = this.api.clone();
                                    this.query_client.update(cx, |qc, cx| {
                                        queries::mutate_clean_trash(qc, api, cx);
                                    });
                                    this.active_modal = None;
                                    this.set_toast("Trash emptied", cx);
                                });
                            }
                        }),
                )
                .into_any_element(),
        });

        let toaster_el = self.build_toaster(is_dark);
        let preview_overlay = preview::render_preview_overlay(self, window, cx);

        let any_popover_open = self.sort_menu_open
            || self.upload_menu_open
            || self.account_menu_open
            || self.tasks_status_menu_open
            || self.tasks_queues_menu_open
            || self.search_filters_open;

        // Transparent click-outside backdrop at priority 20 (right below popovers at 25..30)
        // so clicking anywhere outside any open dropdown immediately dismisses it.
        let popover_dismiss_backdrop = any_popover_open.then(|| {
            let entity = entity.clone();
            gpui::deferred(
                div()
                    .id("popover-outside-dismiss")
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            this.sort_menu_open = false;
                            this.upload_menu_open = false;
                            this.account_menu_open = false;
                            this.tasks_status_menu_open = false;
                            this.tasks_queues_menu_open = false;
                            this.search_filters_open = false;
                            cx.notify();
                        });
                    }),
            )
            .with_priority(20)
        });

        div()
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .font_family(FONT_SANS)
            .bg(c.background)
            .text_color(c.foreground)
            .flex()
            .flex_row()
            .on_action(cx.listener(Self::on_focus_search))
            .on_action(cx.listener(Self::on_close_overlay))
            .on_action(cx.listener(Self::on_navigate_up))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if preview::handle_preview_key_down(this, event, window, cx) {
                    return;
                }
                if event.keystroke.key == "escape" {
                    this.on_close_overlay(&CloseOverlay, window, cx);
                }
            }))
            .when_some(desktop_sidebar_opt, |root, sb| root.child(sb))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(topbar)
                    .child(main_outlet)
                    .when_some(selection_toolbar, |d, bar| d.child(bar))
                    .when_some(clipboard_bar, |d, bar| d.child(bar)),
            )
            .when_some(popover_dismiss_backdrop, |d, b| d.child(b))
            .when_some(mobile_drawer, |d, m| d.child(m))
            .when_some(modal_el, |d, m| d.child(m))
            .when_some(preview_overlay, |d, p| d.child(p))
            .child(toaster_el)
            .into_any_element()
    }
}

fn toolbar_icon_btn(
    id: &'static str,
    icon_path: &'static str,
    color: gpui::Hsla,
    hover_bg: gpui::Hsla,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .size(px(32.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .on_click(on_click)
        .child(icon_svg(icon_path, 15.0, color))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let saved_prefs = prefs::load();
    let cli_dark = args.iter().any(|a| a == "--dark");
    let cli_light = args.iter().any(|a| a == "--light");
    let initial_theme_choice = if cli_dark {
        ThemeChoice::Dark
    } else if cli_light {
        ThemeChoice::Light
    } else {
        saved_prefs.theme
    };
    let start_dark = matches!(initial_theme_choice, ThemeChoice::Dark);
    let start_demo = args.iter().any(|a| a == "--demo");
    let initial_route = args
        .iter()
        .find_map(|a| a.strip_prefix("--route="))
        .map(TeldriveRoute::from_cli_arg)
        .unwrap_or_else(|| {
            if start_demo {
                TeldriveRoute::default()
            } else {
                TeldriveRoute::Login
            }
        });

    let open_menu = args
        .iter()
        .find_map(|a| a.strip_prefix("--open-menu="))
        .map(str::to_string);

    gpui_kit::application()
        .with_assets(assets::TeldriveAssets)
        .run(move |cx: &mut App| {
            assets::register_fonts(cx);
            heroui_tokens::init(cx);
            // Apply Teldrive's exact OKLCH theme overrides (`globals.css`) on top of HeroUI v3.
            theme::apply_teldrive_theme(start_dark, cx);

            cx.bind_keys([
                KeyBinding::new("ctrl-k", FocusSearch, None),
                KeyBinding::new("escape", CloseOverlay, None),
                KeyBinding::new("alt-up", NavigateUp, None),
            ]);

            let (win_w, win_h) = args
                .iter()
                .find_map(|a| a.strip_prefix("--size="))
                .and_then(|s| s.split_once('x'))
                .and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?)))
                .unwrap_or((1360.0, 860.0));
            let bounds = Bounds::centered(None, size(px(win_w), px(win_h)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Teldrive".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let open_menu = open_menu.clone();
            gpui_kit::open_window(options, cx, move |window, cx| {
                let open_menu = open_menu.clone();
                cx.new(|cx| {
                    let mut app = TeldriveApp::new(
                        initial_route.clone(),
                        start_demo,
                        initial_theme_choice,
                        window,
                        cx,
                    );
                    match open_menu.as_deref() {
                        Some("status") => app.tasks_status_menu_open = true,
                        Some("queues") => app.tasks_queues_menu_open = true,
                        Some("sort") => app.sort_menu_open = true,
                        Some("upload") => app.upload_menu_open = true,
                        Some("account") => app.account_menu_open = true,
                        Some("drawer") => app.mobile_sidebar_open = true,
                        _ => {}
                    }
                    app
                })
            })
            .detach_and_log_err(cx);
        });
}
