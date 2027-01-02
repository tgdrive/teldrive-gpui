//! Native GPUI desktop port of Teldrive UI built on HeroUI v3 (`heroui-components`),
//! exact Teldrive OKLCH theme tokens (`theme.rs`), embedded Gravity UI / Icon Park SVGs
//! + Geist font (`assets.rs`), OpenAPI 3.0 codegen (`teldrive-api` via Progenitor),
//! and TanStack Router + Query runtime semantics (`gpui-tanstack`).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod format;
mod platform_icon;
mod prefs;
mod preview;
mod queries;
mod router;
mod settings_view;
mod tasks_view;
mod theme;
mod thumbs;
mod transfers;
mod titlebar;
mod views;

use std::collections::{BTreeSet, HashMap};
use std::str::FromStr;

use gpui::{
    Animation, AnimationExt as _, App, AppContext as _, Bounds, Context, DisplayId, Entity,
    FocusHandle, Focusable as _, FontWeight, InteractiveElement as _, IntoElement, KeyBinding,
    KeyDownEvent, ParentElement, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled, TaskExt as _, TitlebarOptions, Transformation,
    Window, WindowBounds, WindowOptions, actions, div, ease_in_out, percentage, point,
    prelude::FluentBuilder as _, px, size,
};
#[cfg(target_os = "macos")]
use gpui::{Menu, MenuItem, OsAction};
use gpui_base::{Scrollbar, ScrollbarMode};
use gpui_tanstack::{QueryClient, RouteTransition, Router};
use heroui_components::{
    ActiveHeroTheme as _, Avatar, Button, Checkbox, Disableable as _, Drawer, DrawerPlacement,
    HeroSize, Input, InputState, Kbd, Label, Modal,
    Anchor, NumberField, Oklch, Popover, Select, Separator, Sizable as _, Switch, ThemeMode, ToastId,
    ToastOptions, ToastPosition, Toaster, ToasterState,
};
use teldrive_api::{
    TeldriveApi,
    types::{
        FileKind, SharePermission, TelegramCodeVerifyRequest, TelegramCodeVerifyRequestCode,
        TelegramLoginStartRequest, TelegramLoginStartRequestPhoneNumber,
        TelegramPasswordVerifyRequest, TelegramPasswordVerifyRequestPassword,
        PeriodicJob, PeriodicJobCreate, PeriodicJobUpdate, TelegramQrLoginPollRequest,
        UploadImportRequest, UploadImportSource, UploadImportSourceType,
    },
};
use uuid::Uuid;

use crate::assets::{FONT_SANS, icon_svg, icons};
use crate::router::{
    FilesSearch, SearchParams, SettingsTab, SharedBrowseParams, TaskSearch, TeldriveRoute,
};

actions!(
    teldrive,
    [
        FocusSearch,
        NavigateUp,
        NavigateBack,
        NavigateForward,
        RefreshRoute,
        DismissOverlay,
        Quit,
        Hide,
        HideOthers,
        ShowAll,
        CloseWindow,
        MinimizeWindow,
        ZoomWindow,
    ]
);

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
    ConfirmPurgeTasks { status: teldrive_api::types::JobState, count: i64 },
    ConfirmDeleteChannel { channel_id: i64, name: String },
    ConfirmDeleteBot { bot_id: i64, label: String },
    ConfirmRevokeSession { session_id: Uuid, label: String },
    ConfirmRevokeApiKey { api_key_id: Uuid, name: String },
    ConfirmDeletePeriodicJob { job_id: String },
    ConfirmResetPeriodicJobs,
    FolderPicker {
        ids: Vec<String>,
        mode: ClipboardMode,
        browse_parent_id: Option<Uuid>,
        browse_path: String,
        stack: Vec<(Option<Uuid>, String)>,
    },
    OpenShareLink,
    BackgroundUpload,
    PeriodicJobEditor { editing_id: Option<String> },
}

#[derive(Clone)]
pub struct BgUploadSourceDraft {
    pub id: u64,
    pub source_type: UploadImportSourceType,
    pub location_input: Entity<InputState>,
    pub dest_path_input: Entity<InputState>,
    pub exclude_input: Entity<InputState>,
    pub headers_input: Entity<InputState>,
    pub options_expanded: bool,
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
    pub native_window: Option<preview::mpv::NativeWindowHandle>,
    pub preview_find_input: Entity<InputState>,
    pub pdf_password_input: Entity<InputState>,
    pub pdf_page_input: Entity<InputState>,
    pub preview_focus_handle: FocusHandle,
    pub main_outlet_scroll: ScrollHandle,
    pub files_scroll: ScrollHandle,
    pub search_scroll: ScrollHandle,
    pub shared_scroll: ScrollHandle,
    pub loading_more_keys: BTreeSet<String>,
    pub transfers: Vec<transfers::TransferItem>,
    pub transfer_shelf_open: bool,
    pub transfer_poll_active: bool,
    pub thumb_cache: std::cell::RefCell<HashMap<thumbs::ThumbKey, thumbs::ThumbState>>,
    pub share_grant_input: Entity<InputState>,
    pub share_grant_permission: SharePermission,
    pub public_share_input: Entity<InputState>,
    pub public_share_password_input: Entity<InputState>,
    pub public_share_loaded: Option<teldrive_api::types::PublicShare>,
    pub public_share_token: Option<String>,
    pub public_share_password: Option<String>,
    pub public_share_loading: bool,
    pub public_share_error: Option<String>,
    pub bg_upload_dest_input: Entity<InputState>,
    pub bg_upload_sources: Vec<BgUploadSourceDraft>,
    pub bg_upload_next_source_id: u64,
    pub bg_upload_min_size_input: Entity<InputState>,
    pub bg_upload_max_size_input: Entity<InputState>,
    pub bg_upload_chunk_size_mib: f64,
    pub bg_upload_part_concurrency: f64,
    pub bg_upload_exclude_input: Entity<InputState>,
    pub bg_upload_headers_input: Entity<InputState>,
    pub bg_upload_encryption: bool,
    pub bg_upload_advanced_open: bool,
    pub bg_upload_submitting: bool,
    pub bg_upload_error: Option<String>,
    pub pj_id_input: Entity<InputState>,
    pub pj_kind_input: Entity<InputState>,
    pub pj_cron_input: Entity<InputState>,
    pub pj_timezone_input: Entity<InputState>,
    pub pj_queue_input: Entity<InputState>,
    pub pj_tags_input: Entity<InputState>,
    pub pj_args_input: Entity<InputState>,
    pub pj_priority: f64,
    pub pj_max_attempts: f64,
    pub pj_paused: bool,
    pub pj_selected_template: String,
    pub pj_submitting: bool,
    pub pj_error: Option<String>,
    pub saved_window_state: Option<prefs::SavedWindowState>,
    window_state_save_task: Option<gpui::Task<()>>,
    pub refresh_spin_seq: u64,
}

impl TeldriveApp {
    fn new(
        initial_route: TeldriveRoute,
        start_demo: bool,
        initial_theme_choice: ThemeChoice,
        saved_prefs: prefs::UserPrefs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        platform_icon::apply_window_icon(window);

        let resolved_dark = theme::resolve_dark(initial_theme_choice, window.appearance());
        theme::apply_teldrive_theme(resolved_dark, cx);

        cx.observe_window_appearance(window, |this, window, cx| {
            if this.pref_theme_choice == ThemeChoice::System {
                theme::apply_teldrive_theme(theme::is_dark_appearance(window.appearance()), cx);
                cx.notify();
            }
        })
        .detach();

        cx.observe_window_bounds(window, |this, window, cx| {
            this.schedule_window_state_save(window, cx);
        })
        .detach();

        cx.observe_window_display(window, |this, window, cx| {
            this.schedule_window_state_save(window, cx);
        })
        .detach();

        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() && !this.demo_mode {
                this.query_client.update(cx, |qc, cx| qc.on_window_focus(cx));
            }
        })
        .detach();

        let api = TeldriveApi::from_persisted_or_env();
        let has_saved_session =
            !start_demo && initial_route == TeldriveRoute::Login && api.has_session_cookies();
        let boot_route = if has_saved_session {
            TeldriveRoute::default()
        } else {
            initial_route.clone()
        };
        let query_client = cx.new(|_| QueryClient::new());
        let router = cx.new(|_| {
            let mut r = Router::new(boot_route.clone());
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
        let share_grant_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Telegram user ID or @username…"));
        let public_share_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Paste /share/<token> URL or token…"));
        let public_share_password_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Share password (optional)…"));
        let bg_upload_dest_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("/Movies/Incoming or a folder UUID")
        });
        let bg_upload_min_size_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("e.g. 10 MiB"));
        let bg_upload_max_size_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("e.g. 20 GiB"));
        let bg_upload_exclude_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("*.tmp, **/node_modules/**")
        });
        let bg_upload_headers_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Authorization: Bearer … (separate with ;)")
        });
        let initial_bg_source = BgUploadSourceDraft {
            id: 1,
            source_type: UploadImportSourceType::Local,
            location_input: cx.new(|cx| InputState::new(window, cx).placeholder("/srv/media/photos")),
            dest_path_input: cx.new(|cx| InputState::new(window, cx).placeholder("Optional relative subfolder")),
            exclude_input: cx.new(|cx| InputState::new(window, cx).placeholder("*.tmp, **/.git/**")),
            headers_input: cx.new(|cx| InputState::new(window, cx).placeholder("Authorization: Bearer … (separate with ;)")),
            options_expanded: false,
        };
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
        let pj_id_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("e.g. cleanup-stale-uploads"));
        let pj_kind_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("e.g. uploads.cleanup_stale"));
        let pj_cron_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("0 0 * * *"));
        let pj_timezone_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("UTC"));
        let pj_queue_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("cron"));
        let pj_tags_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("maintenance, cleanup"));
        let pj_args_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("{}"));

        if start_demo {
            query_client.update(cx, |qc, cx| queries::seed_demo_cache(qc, cx));
        }

        // Observe QueryClient, Router, and Search input for reactive updates.
        cx.observe(&query_client, |_, _, cx| cx.notify()).detach();
        cx.subscribe(
            &query_client,
            |this, qc, event: &gpui_tanstack::QueryEvent, cx| {
                if let gpui_tanstack::QueryEvent::MutationChanged(name) = event {
                    let st = qc.read(cx).mutation_state(name);
                    if st.is_pending {
                        return;
                    }
                    let (ok_label, err_label) = mutation_toast_labels(name);
                    if let Some(err) = st.error {
                        this.toast_show(
                            ToastOptions::new(format!("{err_label} failed"))
                                .description(err.message)
                                .error(),
                            cx,
                        );
                    } else if st.last_success_at.is_some() {
                        this.toast_show(ToastOptions::new(ok_label).success(), cx);
                    }
                }
            },
        )
        .detach();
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

        if !start_demo && boot_route != TeldriveRoute::Login {
            let api_boot = api.clone();
            query_client.update(cx, |qc, cx| {
                queries::preload_route(&boot_route, qc, api_boot, cx);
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
            pref_locale: prefs::intern_locale(&saved_prefs.locale),
            pref_thumbnails: saved_prefs.thumbnails,
            pref_thumbnail_width: saved_prefs.thumbnail_width.clamp(64.0, 1024.0),
            pref_show_encryption: saved_prefs.show_encryption,
            pref_upload_encrypt: saved_prefs.upload_encrypt,
            pref_upload_conflict: prefs::intern_upload_conflict(&saved_prefs.upload_conflict),
            pref_upload_concurrency: saved_prefs.upload_concurrency.clamp(1.0, 12.0),
            pref_upload_part_size_mib: saved_prefs.upload_part_size_mib.clamp(64.0, 2048.0),
            pref_reader_cache_enabled: saved_prefs.reader_cache_enabled,
            pref_reader_cache_limit_mib: saved_prefs.reader_cache_limit_mib,
            pref_reader_cache_files: prefs::reader_cache_usage().0,
            pref_reader_cache_bytes: prefs::reader_cache_usage().1,
            pref_player_embedded_tracks: saved_prefs.player_embedded_tracks,
            pref_player_embedded_shares: saved_prefs.player_embedded_shares,
            pref_caption_font_family: prefs::intern_caption_font_family(
                &saved_prefs.caption_font_family,
            ),
            pref_caption_font_size: prefs::intern_caption_font_size(&saved_prefs.caption_font_size),
            pref_caption_edge_style: prefs::intern_caption_edge_style(
                &saved_prefs.caption_edge_style,
            ),
            pref_caption_font_scale: saved_prefs.caption_font_scale.clamp(50.0, 200.0),
            pref_caption_text_opacity: saved_prefs.caption_text_opacity.clamp(0.0, 100.0),
            pref_caption_bg_opacity: saved_prefs.caption_bg_opacity.clamp(0.0, 100.0),
            pref_caption_line_height: saved_prefs.caption_line_height.clamp(1.0, 2.0),
            pref_caption_text_color: prefs::intern_caption_color(
                &saved_prefs.caption_text_color,
                "#ffffff",
            ),
            pref_caption_bg_color: prefs::intern_caption_color(
                &saved_prefs.caption_bg_color,
                "#000000",
            ),
            pref_caption_edge_color: prefs::intern_caption_color(
                &saved_prefs.caption_edge_color,
                "#000000",
            ),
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
            native_window: None,
            preview_find_input,
            pdf_password_input,
            pdf_page_input,
            preview_focus_handle: cx.focus_handle(),
            main_outlet_scroll: ScrollHandle::new(),
            files_scroll: ScrollHandle::new(),
            search_scroll: ScrollHandle::new(),
            shared_scroll: ScrollHandle::new(),
            loading_more_keys: BTreeSet::new(),
            transfers: Vec::new(),
            transfer_shelf_open: false,
            transfer_poll_active: false,
            thumb_cache: std::cell::RefCell::new(HashMap::new()),
            share_grant_input,
            share_grant_permission: SharePermission::Read,
            public_share_input,
            public_share_password_input,
            public_share_loaded: None,
            public_share_token: None,
            public_share_password: None,
            public_share_loading: false,
            public_share_error: None,
            bg_upload_dest_input,
            bg_upload_sources: vec![initial_bg_source],
            bg_upload_next_source_id: 2,
            bg_upload_min_size_input,
            bg_upload_max_size_input,
            bg_upload_chunk_size_mib: 512.0,
            bg_upload_part_concurrency: 4.0,
            bg_upload_exclude_input,
            bg_upload_headers_input,
            bg_upload_encryption: saved_prefs.upload_encrypt,
            bg_upload_advanced_open: true,
            bg_upload_submitting: false,
            bg_upload_error: None,
            pj_id_input,
            pj_kind_input,
            pj_cron_input,
            pj_timezone_input,
            pj_queue_input,
            pj_tags_input,
            pj_args_input,
            pj_priority: 1.0,
            pj_max_attempts: 25.0,
            pj_paused: false,
            pj_selected_template: String::new(),
            pj_submitting: false,
            pj_error: None,
            saved_window_state: saved_prefs.window_state,
            window_state_save_task: None,
            refresh_spin_seq: 0,
        };
        if has_saved_session {
            app.restore_persisted_session(cx);
        }
        app
    }

    fn schedule_window_state_save(&mut self, window: &Window, cx: &mut Context<Self>) {
        let (bounds, mode) = match window.window_bounds() {
            WindowBounds::Windowed(b) => (b, prefs::SavedWindowMode::Windowed),
            WindowBounds::Maximized(b) => (b, prefs::SavedWindowMode::Maximized),
            WindowBounds::Fullscreen(b) => (b, prefs::SavedWindowMode::Fullscreen),
        };
        let state = prefs::SavedWindowState {
            x: f32::from(bounds.origin.x),
            y: f32::from(bounds.origin.y),
            width: f32::from(bounds.size.width).max(640.0),
            height: f32::from(bounds.size.height).max(480.0),
            mode,
            display_id: window.display(cx).map(|d| u64::from(d.id())),
        };
        if self.saved_window_state == Some(state) {
            return;
        }
        self.saved_window_state = Some(state);
        self.window_state_save_task = Some(cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(400))
                .await;
            prefs::save_window_state(state);
        }));
    }

    pub fn save_prefs(&self) {
        prefs::save(&prefs::UserPrefs {
            theme: self.pref_theme_choice,
            locale: self.pref_locale.to_string(),
            thumbnails: self.pref_thumbnails,
            thumbnail_width: self.pref_thumbnail_width,
            show_encryption: self.pref_show_encryption,
            upload_encrypt: self.pref_upload_encrypt,
            upload_conflict: self.pref_upload_conflict.to_string(),
            upload_concurrency: self.pref_upload_concurrency,
            upload_part_size_mib: self.pref_upload_part_size_mib,
            reader_cache_enabled: self.pref_reader_cache_enabled,
            reader_cache_limit_mib: self.pref_reader_cache_limit_mib,
            player_embedded_tracks: self.pref_player_embedded_tracks,
            player_embedded_shares: self.pref_player_embedded_shares,
            caption_font_family: self.pref_caption_font_family.to_string(),
            caption_font_size: self.pref_caption_font_size.to_string(),
            caption_edge_style: self.pref_caption_edge_style.to_string(),
            caption_font_scale: self.pref_caption_font_scale,
            caption_text_opacity: self.pref_caption_text_opacity,
            caption_bg_opacity: self.pref_caption_bg_opacity,
            caption_line_height: self.pref_caption_line_height,
            caption_text_color: self.pref_caption_text_color.to_string(),
            caption_bg_color: self.pref_caption_bg_color.to_string(),
            caption_edge_color: self.pref_caption_edge_color.to_string(),
            window_state: self.saved_window_state,
        });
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
                        if matches!(app.router.read(cx).current(), TeldriveRoute::Login) {
                            app.router
                                .update(cx, |r, cx| r.reset(TeldriveRoute::default(), cx));
                        }
                    }
                    Ok(Err(err)) if err.is_unauthorized() => {
                        app.api.clear_cookies();
                        app.connection_status = None;
                        qc_entity.update(cx, |qc, cx| qc.clear(cx));
                        app.login_error =
                            Some("Saved session expired. Please sign in again.".into());
                        app.router
                            .update(cx, |r, cx| r.reset(TeldriveRoute::Login, cx));
                    }
                    _ => {}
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
        self.router
            .update(cx, |r, cx| r.reset(TeldriveRoute::Login, cx));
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

    pub fn has_any_menu_open(&self) -> bool {
        self.account_menu_open
            || self.sort_menu_open
            || self.upload_menu_open
            || self.search_filters_open
            || self.tasks_status_menu_open
            || self.tasks_queues_menu_open
            || self.mobile_sidebar_open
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
        self.share_created_url = None;
        self.active_modal = Some(ActiveModal::Share { id, name });
        cx.notify();
    }

    pub fn new_bg_upload_source(&mut self, window: &mut Window, cx: &mut Context<Self>) -> BgUploadSourceDraft {
        let id = self.bg_upload_next_source_id;
        self.bg_upload_next_source_id = self.bg_upload_next_source_id.saturating_add(1);
        BgUploadSourceDraft {
            id,
            source_type: UploadImportSourceType::Local,
            location_input: cx.new(|cx| InputState::new(window, cx).placeholder("/srv/media/photos")),
            dest_path_input: cx.new(|cx| InputState::new(window, cx).placeholder("Optional relative subfolder")),
            exclude_input: cx.new(|cx| InputState::new(window, cx).placeholder("*.tmp, **/.git/**")),
            headers_input: cx.new(|cx| InputState::new(window, cx).placeholder("Authorization: Bearer … (separate with ;)")),
            options_expanded: false,
        }
    }

    pub fn open_background_upload_modal(
        &mut self,
        current_path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dest = if current_path.trim().is_empty() {
            "/".to_string()
        } else {
            current_path
        };
        self.bg_upload_dest_input
            .update(cx, |input, cx| input.set_value(dest, window, cx));
        self.bg_upload_encryption = self.pref_upload_encrypt;
        self.bg_upload_error = None;
        self.bg_upload_submitting = false;
        if self.bg_upload_sources.is_empty() {
            let src = self.new_bg_upload_source(window, cx);
            self.bg_upload_sources.push(src);
        }
        self.active_modal = Some(ActiveModal::BackgroundUpload);
        cx.notify();
    }
    pub fn open_periodic_job_editor(
        &mut self,
        job: Option<&PeriodicJob>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let api = self.api.clone();
        self.query_client.update(cx, |qc, cx| {
            let _ = queries::ensure_periodic_job_catalog(qc, api, cx);
        });
        if let Some(job) = job {
            let id = job.id.clone();
            let kind = job.kind.clone();
            let cron = job.cron_expression.clone();
            let tz = job.cron_timezone.clone();
            let queue = job.queue.clone();
            let tags = job.tags.join(", ");
            let args = serde_json::to_string(&job.args).unwrap_or_else(|_| "{}".to_string());
            self.pj_id_input
                .update(cx, |i, cx| i.set_value(id.clone(), window, cx));
            self.pj_kind_input
                .update(cx, |i, cx| i.set_value(kind.clone(), window, cx));
            self.pj_cron_input
                .update(cx, |i, cx| i.set_value(cron, window, cx));
            self.pj_timezone_input
                .update(cx, |i, cx| i.set_value(tz, window, cx));
            self.pj_queue_input
                .update(cx, |i, cx| i.set_value(queue, window, cx));
            self.pj_tags_input
                .update(cx, |i, cx| i.set_value(tags, window, cx));
            self.pj_args_input
                .update(cx, |i, cx| i.set_value(args, window, cx));
            self.pj_priority = (job.priority as f64).clamp(1.0, 4.0);
            self.pj_max_attempts = (job.max_attempts as f64).max(1.0);
            self.pj_paused = job.paused;
            self.pj_selected_template = kind;
            self.active_modal = Some(ActiveModal::PeriodicJobEditor {
                editing_id: Some(id),
            });
        } else {
            self.pj_id_input
                .update(cx, |i, cx| i.set_value(String::new(), window, cx));
            self.pj_kind_input
                .update(cx, |i, cx| i.set_value(String::new(), window, cx));
            self.pj_cron_input
                .update(cx, |i, cx| i.set_value("0 0 * * *".to_string(), window, cx));
            self.pj_timezone_input
                .update(cx, |i, cx| i.set_value("UTC".to_string(), window, cx));
            self.pj_queue_input
                .update(cx, |i, cx| i.set_value("cron".to_string(), window, cx));
            self.pj_tags_input
                .update(cx, |i, cx| i.set_value(String::new(), window, cx));
            self.pj_args_input
                .update(cx, |i, cx| i.set_value("{}".to_string(), window, cx));
            self.pj_priority = 1.0;
            self.pj_max_attempts = 25.0;
            self.pj_paused = false;
            self.pj_selected_template = String::new();
            self.active_modal = Some(ActiveModal::PeriodicJobEditor { editing_id: None });
        }
        self.pj_submitting = false;
        self.pj_error = None;
        cx.notify();
    }

    pub fn close_modal(&mut self, cx: &mut Context<Self>) {
        self.active_modal = None;
        self.share_created_url = None;
        self.public_share_loaded = None;
        self.public_share_token = None;
        self.public_share_password = None;
        self.public_share_error = None;
        self.bg_upload_error = None;
        self.bg_upload_submitting = false;
        self.pj_error = None;
        self.pj_submitting = false;
        cx.notify();
    }

    pub fn on_focus_search(&mut self, _: &FocusSearch, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.search_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub fn dismiss_top_overlay(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.has_any_menu_open() {
            self.close_all_menus();
        } else if self.transfer_shelf_open {
            self.transfer_shelf_open = false;
        } else if !self.selected_ids.is_empty() {
            self.selected_ids.clear();
        } else {
            return;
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

    pub fn on_navigate_back(&mut self, _: &NavigateBack, _: &mut Window, cx: &mut Context<Self>) {
        self.router.update(cx, |r, cx| {
            r.back(cx);
        });
    }

    pub fn on_navigate_forward(
        &mut self,
        _: &NavigateForward,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.router.update(cx, |r, cx| {
            r.forward(cx);
        });
    }

    pub fn refresh_current_route(&mut self, cx: &mut Context<Self>) {
        self.refresh_spin_seq = self.refresh_spin_seq.wrapping_add(1).max(1);
        if self.demo_mode {
            cx.notify();
            return;
        }
        let route = self.router.read(cx).current().clone();
        self.query_client.update(cx, |qc, cx| match route {
            TeldriveRoute::Files(_) | TeldriveRoute::Search(_) | TeldriveRoute::Trash => {
                qc.invalidate_prefix(&["files"], cx);
            }
            TeldriveRoute::Shared(_) => {
                qc.invalidate_api::<_, teldrive_api::ops::ListShared>(cx);
                qc.invalidate_prefix(&["shared-folder"], cx);
            }
            TeldriveRoute::SharedWithMe(_) => {
                qc.invalidate_api::<_, teldrive_api::ops::ListSharedWithMe>(cx);
                qc.invalidate_prefix(&["shared-folder"], cx);
            }
            TeldriveRoute::Storage => {
                qc.invalidate_api::<_, teldrive_api::ops::GetStorageStats>(cx);
            }
            TeldriveRoute::Tasks(_) | TeldriveRoute::TaskDetail { .. } => {
                qc.invalidate_api::<_, teldrive_api::ops::ListJobs>(cx);
                qc.invalidate_api::<_, teldrive_api::ops::GetJobStatistics>(cx);
                qc.invalidate_api::<_, teldrive_api::ops::ListJobQueues>(cx);
                qc.invalidate_api::<_, teldrive_api::ops::GetJob>(cx);
            }
            TeldriveRoute::Settings(tab) => match tab {
                SettingsTab::Channels => qc.invalidate_api::<_, teldrive_api::ops::ListChannels>(cx),
                SettingsTab::Bots => qc.invalidate_api::<_, teldrive_api::ops::ListBots>(cx),
                SettingsTab::Sessions => qc.invalidate_api::<_, teldrive_api::ops::ListSessions>(cx),
                SettingsTab::ApiKeys => qc.invalidate_api::<_, teldrive_api::ops::ListApiKeys>(cx),
                SettingsTab::PeriodicJobs => {
                    qc.invalidate_api::<_, teldrive_api::ops::ListPeriodicJobs>(cx);
                    qc.invalidate_api::<_, teldrive_api::ops::GetPeriodicJobCatalog>(cx);
                }
                SettingsTab::Users => qc.invalidate_api::<_, teldrive_api::ops::ListAdminUsers>(cx),
                _ => qc.invalidate_api::<_, teldrive_api::ops::GetCurrentUser>(cx),
            },
            TeldriveRoute::Login => {}
        });
        cx.notify();
    }

    pub fn on_refresh_route(&mut self, _: &RefreshRoute, _: &mut Window, cx: &mut Context<Self>) {
        self.refresh_current_route(cx);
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
        if self.native_window.is_none() {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            #[cfg(target_os = "linux")]
            {
                use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
                if let (Ok(dh), Ok(wh)) = (window.display_handle(), window.window_handle()) {
                    if let (RawDisplayHandle::Wayland(wd), RawWindowHandle::Wayland(ww)) =
                        (dh.as_raw(), wh.as_raw())
                    {
                        self.native_window = Some(preview::mpv::NativeWindowHandle::Wayland {
                            display: wd.display.as_ptr() as usize,
                            surface: ww.surface.as_ptr() as usize,
                        });
                    }
                }
            }
            #[cfg(target_os = "macos")]
            {
                if let Ok(wh) = window.window_handle() {
                    if let RawWindowHandle::AppKit(aw) = wh.as_raw() {
                        self.native_window = Some(preview::mpv::NativeWindowHandle::AppKit {
                            ns_view: aw.ns_view.as_ptr() as usize,
                        });
                    }
                }
            }
            #[cfg(target_os = "windows")]
            {
                if let Ok(wh) = window.window_handle() {
                    if let RawWindowHandle::Win32(ww) = wh.as_raw() {
                        self.native_window = Some(preview::mpv::NativeWindowHandle::Win32 {
                            hwnd: ww.hwnd.get(),
                        });
                    }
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
            let login_titlebar = titlebar::render_titlebar("Sign in", window, cx);
            return div()
                .track_focus(&self.focus_handle)
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .font_family(FONT_SANS)
                .bg(c.background)
                .text_color(c.foreground)
                .when_some(login_titlebar, |d, bar| d.child(bar))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .child(views::render_active_route(self, window, cx)),
                )
                .on_action(|_: &CloseWindow, window, _cx| window.remove_window())
                .on_action(|_: &MinimizeWindow, window, _cx| window.minimize_window())
                .on_action(|_: &ZoomWindow, window, _cx| window.zoom_window())
                .child(self.build_toaster(is_dark))
                .when_some(titlebar::render_resize_handles(window), |d, h| d.child(h))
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
            .child(
                Popover::new("account-menu-popover")
                    .anchor(Anchor::BottomLeft)
                    .open(self.account_menu_open)
                    .on_open_change({
                        let entity = entity.clone();
                        move |open, _, cx| {
                            let open = *open;
                            entity.update(cx, |this, cx| {
                                this.account_menu_open = open;
                                cx.notify();
                            });
                        }
                    })
                    .w(px(236.0))
                    .p(px(6.0))
                    .gap(px(2.0))
                    .trigger_with({
                        let c = *c;
                        let me_profile = me_profile.clone();
                        let me_photo = me_photo.clone();
                        move |_is_open, _, _| {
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
                                .child({
                                    let display_name = me_profile
                                        .as_ref()
                                        .and_then(|p| p.display_name.clone())
                                        .or_else(|| {
                                            me_profile.as_ref().and_then(|p| p.username.clone())
                                        })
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
                                        .or_else(|| {
                                            me_profile.as_ref().and_then(|p| p.username.clone())
                                        })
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
                                })
                                .into_any_element()
                        }
                    })
                    .content({
                        let c = *c;
                        let entity = entity.clone();
                        move |_, _, cx| {
                            let pop = cx.entity();
                            div()
                                .flex()
                                .flex_col()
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
                                            let pop = pop.clone();
                                            move |_, window, cx| {
                                                pop.update(cx, |s, cx| s.dismiss(window, cx));
                                                entity.update(cx, |this, cx| {
                                                    this.account_menu_open = false;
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
                                            let pop = pop.clone();
                                            move |_, window, cx| {
                                                pop.update(cx, |s, cx| s.dismiss(window, cx));
                                                entity.update(cx, |this, cx| {
                                                    this.account_menu_open = false;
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
                                )
                        }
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
            let muted_color = c.muted;
            let drawer = Drawer::new("mobile-sidebar-drawer", "")
                .placement(DrawerPlacement::Left)
                .bare(true)
                .w(sidebar_width)
                .on_close(move |_, _, cx| {
                    entity.update(cx, |this, cx| {
                        this.mobile_sidebar_open = false;
                        cx.notify();
                    });
                })
                .child(
                    div()
                        .relative()
                        .size_full()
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
                );
            (None, Some(drawer))
        } else {
            (None, None)
        };

        // TopBar: exact h-16 (64px) responsive header from `__root.tsx`
        let can_back = self.router.read(cx).can_back();
        let can_forward = self.router.read(cx).can_forward();
        let nav_disabled_color = gpui::Hsla { a: 0.35, ..c.muted };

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
            .gap(px(8.0))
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
                        } else {
                            icons::PANEL_LEFT
                        },
                        16.0,
                        c.muted,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(2.0))
                    .flex_shrink_0()
                    .child(
                        div()
                            .id("btn-nav-back")
                            .size(px(32.0))
                            .rounded(px(10.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(can_back, |d| {
                                let entity = entity.clone();
                                d.cursor_pointer()
                                    .hover(move |s| s.bg(default_hover_bg))
                                    .on_click(move |_, _, cx| {
                                        entity.update(cx, |this, cx| {
                                            this.router.update(cx, |r, cx| {
                                                r.back(cx);
                                            });
                                        });
                                    })
                            })
                            .child(icon_svg(
                                icons::CHEVRON_LEFT,
                                16.0,
                                if can_back { c.foreground } else { nav_disabled_color },
                            )),
                    )
                    .child(
                        div()
                            .id("btn-nav-forward")
                            .size(px(32.0))
                            .rounded(px(10.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(can_forward, |d| {
                                let entity = entity.clone();
                                d.cursor_pointer()
                                    .hover(move |s| s.bg(default_hover_bg))
                                    .on_click(move |_, _, cx| {
                                        entity.update(cx, |this, cx| {
                                            this.router.update(cx, |r, cx| {
                                                r.forward(cx);
                                            });
                                        });
                                    })
                            })
                            .child(icon_svg(
                                icons::CHEVRON_RIGHT,
                                16.0,
                                if can_forward { c.foreground } else { nav_disabled_color },
                            )),
                    )
                    .child({
                        let spin_seq = self.refresh_spin_seq;
                        let refresh_icon = icon_svg(icons::ARROWS_ROTATE_RIGHT, 16.0, c.muted);
                        div()
                            .id("btn-nav-refresh")
                            .size(px(32.0))
                            .rounded(px(10.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(default_hover_bg))
                            .on_click({
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        this.refresh_current_route(cx);
                                    });
                                }
                            })
                            .child(if spin_seq > 0 {
                                refresh_icon
                                    .with_animation(
                                        ("nav-refresh-spin", spin_seq),
                                        Animation::new(std::time::Duration::from_millis(550))
                                            .with_easing(ease_in_out),
                                        |svg, delta| {
                                            svg.with_transformation(Transformation::rotate(
                                                percentage(delta),
                                            ))
                                        },
                                    )
                                    .into_any_element()
                            } else {
                                refresh_icon.into_any_element()
                            })
                    }),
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
                | TeldriveRoute::Settings(_)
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
                        .pt(outlet_py)
                        .pb(px(120.0))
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
                .left(outlet_px)
                .right(outlet_px)
                .bottom(outlet_py + px(16.0))
                .flex()
                .flex_row()
                .justify_center()
                .px(px(16.0))
                .child(
                    div()
                        .occlude()
                        .rounded_full()
                        .border_1()
                        .border_color(c.border)
                        .bg(c.surface.opacity(0.95))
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
                            "sel-move-picker",
                            icons::FOLDER,
                            c.foreground,
                            default_hover_bg,
                            {
                                let entity = entity.clone();
                                let ids = selected_vec.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        this.active_modal = Some(ActiveModal::FolderPicker {
                                            ids: ids.clone(),
                                            mode: ClipboardMode::Cut,
                                            browse_parent_id: None,
                                            browse_path: "/".to_string(),
                                            stack: Vec::new(),
                                        });
                                        cx.notify();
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
                                        let links: Vec<String> = ids_links
                                            .iter()
                                            .filter_map(|id| {
                                                let meta = this.selected_files_meta.get(id);
                                                let is_file = meta
                                                    .map(|(_, k)| *k == teldrive_api::types::FileKind::File)
                                                    .unwrap_or(true);
                                                if !is_file {
                                                    return None;
                                                }
                                                let uuid = uuid::Uuid::parse_str(id).ok()?;
                                                let name = meta
                                                    .map(|(n, _)| n.as_str())
                                                    .unwrap_or("file");
                                                Some(this.api.file_download_url(uuid, name))
                                            })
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
                                {
                                    let ids_dl = selected_vec.clone();
                                    move |_, _, cx| {
                                        entity_dl.update(cx, |this, cx| {
                                            let mut started = 0usize;
                                            for id_str in &ids_dl {
                                                let meta = this.selected_files_meta.get(id_str).cloned();
                                                let is_file = meta
                                                    .as_ref()
                                                    .map(|(_, k)| *k == teldrive_api::types::FileKind::File)
                                                    .unwrap_or(true);
                                                if !is_file {
                                                    continue;
                                                }
                                                if let Ok(uuid) = uuid::Uuid::parse_str(id_str) {
                                                    let name = meta
                                                        .map(|(n, _)| n)
                                                        .filter(|n| !n.is_empty())
                                                        .unwrap_or_else(|| format!("{id_str}.bin"));
                                                    transfers::start_download(this, uuid, name, None, cx);
                                                    started += 1;
                                                }
                                            }
                                            if started == 0 {
                                                this.set_toast("Select a file to download", cx);
                                            }
                                        });
                                    }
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
                    .left(outlet_px)
                    .right(outlet_px)
                    .bottom(outlet_py + px(16.0))
                    .flex()
                    .flex_row()
                    .justify_center()
                    .px(px(16.0))
                    .child(
                        div()
                            .occlude()
                            .rounded_full()
                            .border_1()
                            .border_color(c.border)
                            .bg(c.surface.opacity(0.95))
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
                let existing_shares: Vec<teldrive_api::types::ShareSummary> = shares_snap
                    .as_ref()
                    .and_then(|s| s.data.as_ref())
                    .map(|list| list.items.clone())
                    .unwrap_or_default();
                let active_url = self.share_created_url.clone();

                Modal::new(format!("Share \"{name}\""))
                    .w(px(540.0))
                    .max_w(px(600.0))
                    .description("Manage public link and collaborator access.")
                    .on_close({
                        let entity = entity.clone();
                        move |_, _, cx| entity.update(cx, |this, cx| this.close_modal(cx))
                    })
                    .child(
                        div()
                            .w_full()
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
                            .child({
                                let share_perm = self.share_permission;
                                let share_exp = self.share_expiry_days;
                                let exp_opts: [(u32, &str); 4] = [
                                    (0, "No expiration"),
                                    (1, "1 day"),
                                    (7, "7 days"),
                                    (30, "30 days"),
                                ];
                                let exp_idx = exp_opts
                                    .iter()
                                    .position(|(d, _)| *d == share_exp)
                                    .unwrap_or(2);
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap(px(10.0))
                                    .child(
                                        div().flex_1().child(
                                            Select::new(
                                                "select-share-perm",
                                                vec!["Viewer".into(), "Editor".into()],
                                            )
                                            .label("Permission")
                                            .selected(Some(if share_perm == SharePermission::Edit {
                                                1
                                            } else {
                                                0
                                            }))
                                            .on_select({
                                                let entity = entity.clone();
                                                move |idx, _, cx| {
                                                    let idx = *idx;
                                                    entity.update(cx, |this, cx| {
                                                        this.share_permission = if idx == 1 {
                                                            SharePermission::Edit
                                                        } else {
                                                            SharePermission::Read
                                                        };
                                                        cx.notify();
                                                    });
                                                }
                                            }),
                                        ),
                                    )
                                    .child(
                                        div().flex_1().child(
                                            Select::new(
                                                "select-share-exp",
                                                exp_opts
                                                    .iter()
                                                    .map(|(_, l)| SharedString::from(*l))
                                                    .collect(),
                                            )
                                            .label("Expiration")
                                            .selected(Some(exp_idx))
                                            .on_select({
                                                let entity = entity.clone();
                                                move |idx, _, cx| {
                                                    let days = exp_opts
                                                        .get(*idx)
                                                        .map(|(d, _)| *d)
                                                        .unwrap_or(7);
                                                    entity.update(cx, |this, cx| {
                                                        this.share_expiry_days = days;
                                                        cx.notify();
                                                    });
                                                }
                                            }),
                                        ),
                                    )
                            })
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
                                d.child(
                                    div()
                                        .p(px(10.0))
                                        .rounded(px(8.0))
                                        .bg(c.surface_secondary)
                                        .border_1()
                                        .border_color(c.border)
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(c.success)
                                                .child("New share link (copied — shown once)"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(c.foreground)
                                                .truncate()
                                                .child(url),
                                        ),
                                )
                            })
                            .when(!existing_shares.is_empty(), |d| {
                                let mut rows = div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .max_h(px(140.0))
                                    .overflow_hidden();
                                for (sidx, s) in existing_shares.iter().enumerate() {
                                    let share_id = s.id;
                                    let perm_lbl = if s.permission == SharePermission::Edit {
                                        "Edit"
                                    } else {
                                        "Read"
                                    };
                                    let pw_lbl = if s.password_protected {
                                        " · Password"
                                    } else {
                                        ""
                                    };
                                    let dl_lbl = format!(
                                        "{} download{}",
                                        s.download_count,
                                        if s.download_count == 1 { "" } else { "s" }
                                    );
                                    let entity_rev = entity.clone();
                                    rows = rows.child(
                                        div()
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
                                                    .text_size(px(12.0))
                                                    .text_color(c.foreground)
                                                    .truncate()
                                                    .child(format!("{perm_lbl}{pw_lbl} · {dl_lbl}")),
                                            )
                                            .child(
                                                Button::new(SharedString::from(format!(
                                                    "modal-share-revoke-{sidx}"
                                                )))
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
                                            ),
                                    );
                                }
                                d.child(rows)
                            })
                            .when_some(file_uuid, |d, fid| {
                                let grants_api = self.api.clone();
                                let grants_snap = self.query_client.update(cx, |qc, cx| {
                                    queries::ensure_file_grants(qc, grants_api, fid, cx)
                                });
                                let grants = grants_snap
                                    .data
                                    .as_ref()
                                    .map(|v| (**v).clone())
                                    .unwrap_or_default();
                                let grant_perm = self.share_grant_permission;
                                let entity_grant = entity.clone();
                                d.child(
                                    div()
                                        .pt(px(10.0))
                                        .border_t_1()
                                        .border_color(c.border)
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        .child(Label::new("People with access"))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .child(
                                                            Input::new(&self.share_grant_input)
                                                                .secondary(),
                                                        ),
                                                )
                                                .child(
                                                    div().w(px(110.0)).child(
                                                        Select::new(
                                                            "select-share-grant-perm",
                                                            vec!["Viewer".into(), "Editor".into()],
                                                        )
                                                        .selected(Some(
                                                            if grant_perm == SharePermission::Edit {
                                                                1
                                                            } else {
                                                                0
                                                            },
                                                        ))
                                                        .on_select({
                                                            let entity = entity.clone();
                                                            move |idx, _, cx| {
                                                                let idx = *idx;
                                                                entity.update(cx, |this, cx| {
                                                                    this.share_grant_permission =
                                                                        if idx == 1 {
                                                                            SharePermission::Edit
                                                                        } else {
                                                                            SharePermission::Read
                                                                        };
                                                                    cx.notify();
                                                                });
                                                            }
                                                        }),
                                                    ),
                                                )
                                                .child(
                                                    Button::new("share-grant-add-btn")
                                                        .label("Grant")
                                                        .primary()
                                                        .with_size(HeroSize::Sm)
                                                        .on_click(move |_, _, cx| {
                                                            entity_grant.update(cx, |this, cx| {
                                                                let raw = this
                                                                    .share_grant_input
                                                                    .read(cx)
                                                                    .value()
                                                                    .trim()
                                                                    .trim_start_matches('@')
                                                                    .to_string();
                                                                if raw.is_empty() {
                                                                    this.set_toast(
                                                                        "Enter a Telegram user ID or @username",
                                                                        cx,
                                                                    );
                                                                    return;
                                                                }
                                                                let perm = this.share_grant_permission;
                                                                if let Ok(uid) = raw.parse::<i64>() {
                                                                    let api = this.api.clone();
                                                                    this.query_client.update(cx, |qc, cx| {
                                                                        queries::mutate_create_file_grant(
                                                                            qc, api, fid, uid, perm, cx,
                                                                        );
                                                                    });
                                                                    this.set_toast(
                                                                        format!("Granted access to user {uid}"),
                                                                        cx,
                                                                    );
                                                                } else {
                                                                    let api = this.api.clone();
                                                                    let q = raw.clone();
                                                                    cx.spawn(async move |this, cx| {
                                                                        let api_req = api.clone();
                                                                        let q_req = q.clone();
                                                                        let found = gpui_tanstack::tokio_runtime()
                                                                            .spawn(async move {
                                                                                queries::search_users_direct(
                                                                                    api_req,
                                                                                    q_req,
                                                                                )
                                                                                .await
                                                                            })
                                                                            .await;
                                                                        let _ = this.update(cx, |app, cx| {
                                                                            match found {
                                                                                Ok(Ok(users)) => {
                                                                                    if let Some(u) = users.first() {
                                                                                        let uid = u.user_id;
                                                                                        let label = u
                                                                                            .username
                                                                                            .as_deref()
                                                                                            .map(|s| format!("@{s}"))
                                                                                            .unwrap_or_else(|| u.display_name.clone().unwrap_or_else(|| format!("User #{uid}")));
                                                                                        app.query_client.update(cx, |qc, cx| {
                                                                                            queries::mutate_create_file_grant(
                                                                                                qc, api, fid, uid, perm, cx,
                                                                                            );
                                                                                        });
                                                                                        app.set_toast(
                                                                                            format!("Granted access to {label}"),
                                                                                            cx,
                                                                                        );
                                                                                    } else {
                                                                                        app.set_toast(
                                                                                            format!("No Teldrive user matching \"{q}\""),
                                                                                            cx,
                                                                                        );
                                                                                    }
                                                                                }
                                                                                Ok(Err(e)) => {
                                                                                    app.set_toast(
                                                                                        format!("User lookup failed: {}", e.message),
                                                                                        cx,
                                                                                    );
                                                                                }
                                                                                Err(e) => {
                                                                                    app.set_toast(
                                                                                        format!("User lookup failed: {e}"),
                                                                                        cx,
                                                                                    );
                                                                                }
                                                                            }
                                                                        });
                                                                    })
                                                                    .detach();
                                                                }
                                                            });
                                                        }),
                                                ),
                                        )
                                        .when(!grants.is_empty(), |col| {
                                            let mut list = div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(4.0))
                                                .max_h(px(140.0))
                                                .overflow_hidden();
                                            for (gidx, g) in grants.iter().enumerate() {
                                                let grant_id = g.id;
                                                let label = g
                                                    .grantee_display_name
                                                    .clone()
                                                    .or_else(|| {
                                                        g.grantee_username
                                                            .as_ref()
                                                            .map(|u| format!("@{u}"))
                                                    })
                                                    .unwrap_or_else(|| {
                                                        format!("User #{}", g.grantee_user_id)
                                                    });
                                                let perm_str = if g.permission == SharePermission::Edit {
                                                    "Edit"
                                                } else {
                                                    "Read"
                                                };
                                                let entity_r = entity.clone();
                                                list = list.child(
                                                    div()
                                                        .px(px(8.0))
                                                        .py(px(5.0))
                                                        .rounded(px(6.0))
                                                        .bg(c.surface_secondary)
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .justify_between()
                                                        .gap(px(8.0))
                                                        .child(
                                                            div()
                                                                .text_size(px(12.0))
                                                                .text_color(c.foreground)
                                                                .truncate()
                                                                .child(format!("{label} · {perm_str}")),
                                                        )
                                                        .child(
                                                            Button::new(SharedString::from(format!(
                                                                "revoke-grant-{gidx}"
                                                            )))
                                                            .label("Revoke")
                                                            .danger_soft()
                                                            .with_size(HeroSize::Sm)
                                                            .on_click(move |_, _, cx| {
                                                                entity_r.update(cx, |this, cx| {
                                                                    let api = this.api.clone();
                                                                    this.query_client.update(cx, |qc, cx| {
                                                                        queries::mutate_revoke_file_grant(
                                                                            qc, api, grant_id, cx,
                                                                        );
                                                                    });
                                                                    this.set_toast(
                                                                        "Access grant revoked",
                                                                        cx,
                                                                    );
                                                                });
                                                            }),
                                                        ),
                                                );
                                            }
                                            col.child(list)
                                        }),
                                )
                            })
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
                                            this.set_toast("Share link copied to clipboard", cx);
                                        } else if let Some(fid) = file_uuid {
                                            if this.demo_mode {
                                                let demo_url = format!(
                                                    "{}/share/{fid}",
                                                    this.api.origin_url()
                                                );
                                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                                    demo_url.clone(),
                                                ));
                                                this.share_created_url = Some(demo_url);
                                                this.set_toast("Share link created & copied", cx);
                                            } else {
                                                let api = this.api.clone();
                                                let perm = this.share_permission;
                                                let expiry_days = (this.share_expiry_days > 0)
                                                    .then_some(this.share_expiry_days as u32);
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
                                                this.set_toast("Creating share link…", cx);
                                                cx.spawn(async move |this, cx| {
                                                    let res = gpui_tanstack::tokio_runtime()
                                                        .spawn(async move {
                                                            queries::create_share_direct(
                                                                api,
                                                                fid,
                                                                perm,
                                                                password,
                                                                expiry_days,
                                                            )
                                                            .await
                                                        })
                                                        .await;
                                                    let _ = this.update(cx, |app, cx| match res {
                                                        Ok(Ok(created)) => {
                                                            let raw_url = created.public_url.trim();
                                                            let full_url = if raw_url.starts_with("http://")
                                                                || raw_url.starts_with("https://")
                                                            {
                                                                raw_url.to_string()
                                                            } else {
                                                                format!(
                                                                    "{}/{}",
                                                                    app.api.origin_url(),
                                                                    raw_url.trim_start_matches('/')
                                                                )
                                                            };
                                                            cx.write_to_clipboard(
                                                                gpui::ClipboardItem::new_string(
                                                                    full_url.clone(),
                                                                ),
                                                            );
                                                            app.share_created_url = Some(full_url);
                                                            app.query_client.update(cx, |qc, cx| {
                                                                qc.invalidate_api::<_, teldrive_api::ops::ListFileShares>(cx);
                                                                qc.invalidate_api::<_, teldrive_api::ops::ListShared>(cx);
                                                            });
                                                            app.set_toast(
                                                                "Share link created & copied to clipboard",
                                                                cx,
                                                            );
                                                        }
                                                        Ok(Err(e)) => {
                                                            app.set_toast(
                                                                format!(
                                                                    "Failed to create share link: {}",
                                                                    e.message
                                                                ),
                                                                cx,
                                                            );
                                                        }
                                                        Err(e) => {
                                                            app.set_toast(
                                                                format!(
                                                                    "Failed to create share link: {e}"
                                                                ),
                                                                cx,
                                                            );
                                                        }
                                                    });
                                                })
                                                .detach();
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
                                    if !this.demo_mode && !uuids.is_empty() {
                                        let api = this.api.clone();
                                        this.query_client.update(cx, |qc, cx| {
                                            queries::mutate_bulk_trash_files(qc, api, uuids, cx);
                                        });
                                    }
                                    this.active_modal = None;
                                    this.selected_ids.clear();
                                    this.selected_files_meta.clear();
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
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    if !this.demo_mode {
                                        let api = this.api.clone();
                                        this.query_client.update(cx, |qc, cx| {
                                            queries::mutate_purge_file(qc, api, id, cx);
                                        });
                                    }
                                    this.active_modal = None;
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
                                });
                            }
                        }),
                )
                .into_any_element(),

            ActiveModal::ConfirmPurgeTasks { status, count } => {
                let status_label = format!("{status:?}").to_lowercase();
                Modal::new(format!("Clean {status_label} tasks?"))
                    .description(format!(
                        "Remove {count} {status_label} task(s)? This action cannot be undone."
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
                        Button::new("modal-confirm-purge-tasks")
                            .label("Clean")
                            .danger()
                            .on_click({
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        tasks_view::purge_tasks_by_status(this, status, cx);
                                        this.active_modal = None;
                                    });
                                }
                            }),
                    )
                    .into_any_element()
            }

            ActiveModal::ConfirmDeleteChannel { channel_id, name } => Modal::new("Delete channel?")
                .description(format!(
                    "Remove channel \"{name}\" from Teldrive? Files stored in this channel will no longer be accessible."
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
                    Button::new("modal-confirm-del-channel")
                        .label("Delete")
                        .danger()
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    let api = this.api.clone();
                                    this.query_client.update(cx, |qc, cx| {
                                        queries::mutate_delete_channel(qc, api, channel_id, cx);
                                    });
                                    this.active_modal = None;
                                });
                            }
                        }),
                )
                .into_any_element(),

            ActiveModal::ConfirmDeleteBot { bot_id, label } => Modal::new("Remove bot?")
                .description(format!(
                    "Remove worker bot {label}? Active transfers using this bot may be interrupted."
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
                    Button::new("modal-confirm-del-bot")
                        .label("Remove")
                        .danger()
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    let api = this.api.clone();
                                    this.query_client.update(cx, |qc, cx| {
                                        queries::mutate_delete_bot(qc, api, bot_id, cx);
                                    });
                                    this.active_modal = None;
                                });
                            }
                        }),
                )
                .into_any_element(),

            ActiveModal::ConfirmRevokeSession { session_id, label } => {
                Modal::new("Revoke session?")
                    .description(format!(
                        "Sign out \"{label}\"? That device will need to log in again."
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
                        Button::new("modal-confirm-revoke-session")
                            .label("Revoke")
                            .danger()
                            .on_click({
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        let api = this.api.clone();
                                        this.query_client.update(cx, |qc, cx| {
                                            queries::mutate_revoke_session(qc, api, session_id, cx);
                                        });
                                        this.active_modal = None;
                                    });
                                }
                            }),
                    )
                    .into_any_element()
            }

            ActiveModal::ConfirmRevokeApiKey { api_key_id, name } => Modal::new("Revoke API key?")
                .description(format!(
                    "Revoke \"{name}\"? Any clients using this key will lose access immediately."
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
                    Button::new("modal-confirm-revoke-apikey")
                        .label("Revoke")
                        .danger()
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    let api = this.api.clone();
                                    this.query_client.update(cx, |qc, cx| {
                                        queries::mutate_revoke_api_key(qc, api, api_key_id, cx);
                                    });
                                    this.active_modal = None;
                                });
                            }
                        }),
                )
                .into_any_element(),

            ActiveModal::ConfirmDeletePeriodicJob { job_id } => Modal::new("Delete periodic job?")
                .description(format!(
                    "Delete scheduled job \"{job_id}\"? It will no longer run automatically."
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
                    Button::new("modal-confirm-del-pj")
                        .label("Delete")
                        .danger()
                        .on_click({
                            let entity = entity.clone();
                            let jid = job_id.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    let api = this.api.clone();
                                    this.query_client.update(cx, |qc, cx| {
                                        queries::mutate_delete_periodic_job(
                                            qc,
                                            api,
                                            jid.clone(),
                                            cx,
                                        );
                                    });
                                    this.active_modal = None;
                                });
                            }
                        }),
                )
                .into_any_element(),

            ActiveModal::ConfirmResetPeriodicJobs => Modal::new("Reset periodic jobs?")
                .description(
                    "Restore all built-in periodic jobs to their default schedules? Custom edits will be overwritten.",
                )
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
                    Button::new("modal-confirm-reset-pj")
                        .label("Reset defaults")
                        .danger()
                        .on_click({
                            let entity = entity.clone();
                            move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    let api = this.api.clone();
                                    this.query_client.update(cx, |qc, cx| {
                                        queries::mutate_reset_periodic_jobs(qc, api, cx);
                                    });
                                    this.active_modal = None;
                                });
                            }
                        }),
                )
                .into_any_element(),

            ActiveModal::FolderPicker {
                ids,
                mode,
                browse_parent_id,
                browse_path,
                stack,
            } => {
                let api = self.api.clone();
                let snap = self.query_client.update(cx, |qc, cx| {
                    queries::ensure_folder_picker_children(qc, api, browse_parent_id, cx)
                });
                let folders = snap
                    .data
                    .as_ref()
                    .map(|d| d.items.clone())
                    .unwrap_or_default();
                let is_move = mode == ClipboardMode::Cut;
                let title = if is_move {
                    format!("Move {} item(s)", ids.len())
                } else {
                    format!("Copy {} item(s)", ids.len())
                };
                let mut folder_list = div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(4.0));

                if !stack.is_empty() {
                    let entity_up = entity.clone();
                    let ids_up = ids.clone();
                    let mut prev_stack = stack.clone();
                    let (prev_pid, prev_path) = prev_stack.pop().unwrap_or((None, "/".to_string()));
                    folder_list = folder_list.child(
                        div()
                            .id("folder-picker-up")
                            .px(px(10.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .cursor_pointer()
                            .hover(move |s| s.bg(default_hover_bg))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .on_click(move |_, _, cx| {
                                entity_up.update(cx, |this, cx| {
                                    this.active_modal = Some(ActiveModal::FolderPicker {
                                        ids: ids_up.clone(),
                                        mode,
                                        browse_parent_id: prev_pid,
                                        browse_path: prev_path.clone(),
                                        stack: prev_stack.clone(),
                                    });
                                    cx.notify();
                                });
                            })
                            .child(icon_svg(icons::ARROW_LEFT, 14.0, c.muted))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(c.muted)
                                    .child(".. (Parent folder)"),
                            ),
                    );
                }

                if folders.is_empty() && snap.is_fetching {
                    folder_list = folder_list.child(
                        div()
                            .p(px(12.0))
                            .text_size(px(12.0))
                            .text_color(c.muted)
                            .child("Loading folders…"),
                    );
                } else if folders.is_empty() {
                    folder_list = folder_list.child(
                        div()
                            .p(px(12.0))
                            .text_size(px(12.0))
                            .text_color(c.muted)
                            .child("No subfolders here"),
                    );
                } else {
                    for (fidx, folder) in folders.iter().enumerate() {
                        let fid = folder.id;
                        let fname = folder.name.clone();
                        let next_path = if browse_path == "/" {
                            format!("/{fname}")
                        } else {
                            format!("{}/{fname}", browse_path.trim_end_matches('/'))
                        };
                        let mut next_stack = stack.clone();
                        next_stack.push((browse_parent_id, browse_path.clone()));
                        let ids_c = ids.clone();
                        let entity_f = entity.clone();
                        folder_list = folder_list.child(
                            div()
                                .id(SharedString::from(format!("folder-pick-{fidx}")))
                                .px(px(10.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(default_hover_bg))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .on_click(move |_, _, cx| {
                                    entity_f.update(cx, |this, cx| {
                                        this.active_modal = Some(ActiveModal::FolderPicker {
                                            ids: ids_c.clone(),
                                            mode,
                                            browse_parent_id: Some(fid),
                                            browse_path: next_path.clone(),
                                            stack: next_stack.clone(),
                                        });
                                        cx.notify();
                                    });
                                })
                                .child(icon_svg(icons::FOLDER, 15.0, c.accent))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(13.0))
                                        .text_color(c.foreground)
                                        .truncate()
                                        .child(fname),
                                )
                                .child(icon_svg(icons::CHEVRON_RIGHT, 12.0, c.muted)),
                        );
                    }
                }

                Modal::new(title)
                    .description(format!("Destination: {browse_path}"))
                    .on_close({
                        let entity = entity.clone();
                        move |_, _, cx| entity.update(cx, |this, cx| this.close_modal(cx))
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        Button::new("fp-mode-move")
                                            .label("Move")
                                            .variant(if is_move {
                                                heroui_components::ButtonVariant::Primary
                                            } else {
                                                heroui_components::ButtonVariant::Secondary
                                            })
                                            .with_size(HeroSize::Sm)
                                            .on_click({
                                                let entity = entity.clone();
                                                let ids = ids.clone();
                                                let bp = browse_path.clone();
                                                let st = stack.clone();
                                                move |_, _, cx| {
                                                    entity.update(cx, |this, cx| {
                                                        this.active_modal =
                                                            Some(ActiveModal::FolderPicker {
                                                                ids: ids.clone(),
                                                                mode: ClipboardMode::Cut,
                                                                browse_parent_id,
                                                                browse_path: bp.clone(),
                                                                stack: st.clone(),
                                                            });
                                                        cx.notify();
                                                    });
                                                }
                                            }),
                                    )
                                    .child(
                                        Button::new("fp-mode-copy")
                                            .label("Copy")
                                            .variant(if !is_move {
                                                heroui_components::ButtonVariant::Primary
                                            } else {
                                                heroui_components::ButtonVariant::Secondary
                                            })
                                            .with_size(HeroSize::Sm)
                                            .on_click({
                                                let entity = entity.clone();
                                                let ids = ids.clone();
                                                let bp = browse_path.clone();
                                                let st = stack.clone();
                                                move |_, _, cx| {
                                                    entity.update(cx, |this, cx| {
                                                        this.active_modal =
                                                            Some(ActiveModal::FolderPicker {
                                                                ids: ids.clone(),
                                                                mode: ClipboardMode::Copy,
                                                                browse_parent_id,
                                                                browse_path: bp.clone(),
                                                                stack: st.clone(),
                                                            });
                                                        cx.notify();
                                                    });
                                                }
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .id("folder-picker-scroll")
                                    .w_full()
                                    .max_h(px(280.0))
                                    .overflow_y_scroll()
                                    .pr(px(4.0))
                                    .child(folder_list),
                            ),
                    )
                    .footer_child(
                        Button::new("fp-cancel")
                            .label("Cancel")
                            .ghost()
                            .on_click({
                                let entity = entity.clone();
                                move |_, _, cx| entity.update(cx, |this, cx| this.close_modal(cx))
                            }),
                    )
                    .footer_child(
                        Button::new("fp-confirm")
                            .label(if is_move { "Move here" } else { "Copy here" })
                            .primary()
                            .on_click({
                                let entity = entity.clone();
                                let ids = ids.clone();
                                let dest_path = browse_path.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        let uuids: Vec<Uuid> = ids
                                            .iter()
                                            .filter_map(|s| Uuid::parse_str(s).ok())
                                            .collect();
                                        let count = uuids.len();
                                        if !uuids.is_empty() && !this.demo_mode {
                                            let api = this.api.clone();
                                            this.query_client.update(cx, |qc, cx| {
                                                if is_move {
                                                    queries::mutate_bulk_move_files(
                                                        qc,
                                                        api,
                                                        uuids,
                                                        browse_parent_id,
                                                        cx,
                                                    );
                                                } else {
                                                    queries::mutate_copy_files(
                                                        qc,
                                                        api,
                                                        uuids,
                                                        browse_parent_id,
                                                        cx,
                                                    );
                                                }
                                            });
                                        }
                                        this.active_modal = None;
                                        this.clear_selection(cx);
                                        let verb = if is_move { "Moved" } else { "Copied" };
                                        this.set_toast(
                                            format!("{verb} {count} item(s) to {dest_path}"),
                                            cx,
                                        );
                                    });
                                }
                            }),
                    )
                    .into_any_element()
            }

            ActiveModal::OpenShareLink => {
                let loaded = self.public_share_loaded.clone();
                let loading = self.public_share_loading;
                let err_msg = self.public_share_error.clone();

                Modal::new("Open public share link")
                    .description("Paste a /share/<token> URL or share token to open.")
                    .on_close({
                        let entity = entity.clone();
                        move |_, _, cx| entity.update(cx, |this, cx| this.close_modal(cx))
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .child(Label::new("Share URL or token"))
                            .child(Input::new(&self.public_share_input).secondary())
                            .child(Input::new(&self.public_share_password_input).secondary())
                            .when(loading, |d| {
                                d.child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(c.muted)
                                        .child("Fetching share info…"),
                                )
                            })
                            .when_some(err_msg, |d, err| {
                                d.child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(c.danger)
                                        .child(err),
                                )
                            })
                            .when_some(loaded.clone(), |d, share| {
                                let fname = share.file.name.clone();
                                let fsize = share
                                    .file
                                    .size
                                    .map(format::format_bytes)
                                    .unwrap_or_else(|| "Folder".to_string());
                                let fid = share.file.id;
                                let file_entry = share.file.clone();
                                let entity_dl = entity.clone();
                                let entity_prev = entity.clone();
                                d.child(
                                    div()
                                        .p(px(12.0))
                                        .rounded(px(8.0))
                                        .bg(c.surface_secondary)
                                        .border_1()
                                        .border_color(c.border)
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_size(px(14.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(c.foreground)
                                                .truncate()
                                                .child(fname.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(c.muted)
                                                .child(format!(
                                                    "{fsize} · {}",
                                                    if share.password_protected {
                                                        "Password protected"
                                                    } else {
                                                        "Public"
                                                    }
                                                )),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .gap(px(8.0))
                                                .child(
                                                    Button::new("public-share-download")
                                                        .label("Download")
                                                        .primary()
                                                        .with_size(HeroSize::Sm)
                                                        .on_click(move |_, _, cx| {
                                                            let fname_c = fname.clone();
                                                            let size_c = file_entry.size;
                                                            entity_dl.update(cx, |this, cx| {
                                                                if let Some(tok) =
                                                                    this.public_share_token.clone()
                                                                {
                                                                    let pw = this
                                                                        .public_share_password
                                                                        .clone();
                                                                    transfers::start_public_share_download(
                                                                        this,
                                                                        tok,
                                                                        None,
                                                                        fname_c.clone(),
                                                                        pw,
                                                                        size_c,
                                                                        cx,
                                                                    );
                                                                } else {
                                                                    transfers::start_download(
                                                                        this,
                                                                        fid,
                                                                        fname_c.clone(),
                                                                        size_c,
                                                                        cx,
                                                                    );
                                                                }
                                                                this.active_modal = None;
                                                            });
                                                        }),
                                                )
                                                .when(!share.password_protected, |row| {
                                                    let entity_cp = entity.clone();
                                                    let fname_cp = share.file.name.clone();
                                                    row.child(
                                                        Button::new("public-share-copy-link")
                                                            .label("Copy direct link")
                                                            .secondary()
                                                            .with_size(HeroSize::Sm)
                                                            .on_click(move |_, _, cx| {
                                                                let fname_cp = fname_cp.clone();
                                                                entity_cp.update(cx, |this, cx| {
                                                                    if let Some(ref tok) =
                                                                        this.public_share_token
                                                                    {
                                                                        let url = format!(
                                                                            "{}?download=1",
                                                                            this.api.public_share_content_url(
                                                                                tok,
                                                                                None,
                                                                                &fname_cp,
                                                                            )
                                                                        );
                                                                        cx.write_to_clipboard(
                                                                            gpui::ClipboardItem::new_string(url),
                                                                        );
                                                                        this.set_toast(
                                                                            "Direct download link copied",
                                                                            cx,
                                                                        );
                                                                    }
                                                                });
                                                            }),
                                                    )
                                                })
                                                .when_some(
                                                    preview::classify_file(
                                                        &share.file.name,
                                                        share.file.mime_type.as_deref(),
                                                        share.file.kind,
                                                    ),
                                                    |row, kind| {
                                                        let item = preview::PreviewItem {
                                                            id: share.file.id,
                                                            name: share.file.name.clone(),
                                                            mime_type: share.file.mime_type.clone(),
                                                            size: share.file.size,
                                                            kind,
                                                        };
                                                        row.child(
                                                            Button::new("public-share-preview")
                                                                .label("Preview")
                                                                .secondary()
                                                                .with_size(HeroSize::Sm)
                                                                .on_click(move |_, _, cx| {
                                                                    let item_c = item.clone();
                                                                    entity_prev.update(
                                                                        cx,
                                                                        |this, cx| {
                                                                            this.active_modal =
                                                                                None;
                                                                            this.open_preview(
                                                                                vec![item_c],
                                                                                0,
                                                                                cx,
                                                                            );
                                                                        },
                                                                    );
                                                                }),
                                                        )
                                                    },
                                                ),
                                        ),
                                )
                            }),
                    )
                    .footer_child(
                        Button::new("open-share-close")
                            .label("Close")
                            .ghost()
                            .on_click({
                                let entity = entity.clone();
                                move |_, _, cx| entity.update(cx, |this, cx| this.close_modal(cx))
                            }),
                    )
                    .footer_child(
                        Button::new("open-share-fetch")
                            .label("Load share")
                            .primary()
                            .on_click({
                                let entity = entity.clone();
                                move |_, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        let raw = this
                                            .public_share_input
                                            .read(cx)
                                            .value()
                                            .trim()
                                            .to_string();
                                        if raw.is_empty() {
                                            this.public_share_error =
                                                Some("Enter a share URL or token".to_string());
                                            cx.notify();
                                            return;
                                        }
                                        let token = raw
                                            .split("/share/")
                                            .nth(1)
                                            .unwrap_or(&raw)
                                            .split(&['?', '#', '/'][..])
                                            .next()
                                            .unwrap_or("")
                                            .trim()
                                            .to_string();
                                        let pw_raw = this
                                            .public_share_password_input
                                            .read(cx)
                                            .value()
                                            .trim()
                                            .to_string();
                                        let pw = (!pw_raw.is_empty()).then_some(pw_raw);
                                        let api = this.api.clone();
                                        this.public_share_loading = true;
                                        this.public_share_error = None;
                                        this.public_share_loaded = None;
                                        this.public_share_token = None;
                                        this.public_share_password = None;
                                        cx.notify();
                                        let tok_save = token.clone();
                                        let pw_save = pw.clone();
                                        cx.spawn(async move |this, cx| {
                                            let res = gpui_tanstack::tokio_runtime()
                                                .spawn(async move {
                                                    queries::fetch_public_share(api, token, pw)
                                                        .await
                                                })
                                                .await;
                                            let _ = this.update(cx, |app, cx| {
                                                app.public_share_loading = false;
                                                match res {
                                                    Ok(Ok(share)) => {
                                                        app.public_share_token = Some(tok_save);
                                                        app.public_share_password = pw_save;
                                                        app.public_share_loaded = Some(share);
                                                    }
                                                    Ok(Err(e)) => {
                                                        app.public_share_error = Some(e.message);
                                                    }
                                                    Err(e) => {
                                                        app.public_share_error =
                                                            Some(e.to_string());
                                                    }
                                                }
                                                cx.notify();
                                            });
                                        })
                                        .detach();
                                    });
                                }
                            }),
                    )
                    .into_any_element()
            }
            ActiveModal::BackgroundUpload => {
                let entity_add = entity.clone();
                let entity_submit = entity.clone();
                let entity_close = entity.clone();
                let entity_adv = entity.clone();
                let entity_enc = entity.clone();
                let entity_chunk = entity.clone();
                let entity_parts = entity.clone();
                let sources_snapshot = self.bg_upload_sources.clone();
                let single_source = sources_snapshot.len() <= 1;
                let submitting = self.bg_upload_submitting;
                let adv_open = self.bg_upload_advanced_open;
                let encryption = self.bg_upload_encryption;
                let chunk_mib = self.bg_upload_chunk_size_mib;
                let part_conc = self.bg_upload_part_concurrency;
                let bg_err = self.bg_upload_error.clone();

                let mut sources_col = div().w_full().flex_shrink_0().flex().flex_col().gap(px(10.0));
                for (idx, src) in sources_snapshot.iter().enumerate() {
                    let sid = src.id;
                    let is_local = src.source_type == UploadImportSourceType::Local;
                    let expanded = src.options_expanded;
                    let entity_rm = entity.clone();
                    let entity_local = entity.clone();
                    let entity_http = entity.clone();
                    let entity_opts = entity.clone();

                    sources_col = sources_col.child(
                        div()
                            .w_full()
                            .flex_shrink_0()
                            .rounded(px(12.0))
                            .border_1()
                            .border_color(c.border)
                            .bg(c.surface_secondary)
                            .p(px(14.0))
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(1.0))
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(c.muted)
                                                    .child(format!("SOURCE {}", idx + 1)),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(c.muted)
                                                    .child(if is_local {
                                                        "Server-local path or directory"
                                                    } else {
                                                        "Direct HTTP/HTTPS URL"
                                                    }),
                                            ),
                                    )
                                    .child(
                                        Button::new(SharedString::from(format!("bg-src-rm-{sid}")))
                                            .label("Remove")
                                            .ghost()
                                            .with_size(HeroSize::Sm)
                                            .disabled(single_source || submitting)
                                            .on_click(move |_, _, cx| {
                                                entity_rm.update(cx, |this, cx| {
                                                    if this.bg_upload_sources.len() > 1 {
                                                        this.bg_upload_sources
                                                            .retain(|s| s.id != sid);
                                                        cx.notify();
                                                    }
                                                });
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "bg-src-local-{sid}"
                                        )))
                                        .label("Local path")
                                        .with_size(HeroSize::Sm)
                                        .when(is_local, |b| b.secondary())
                                        .when(!is_local, |b| b.ghost())
                                        .on_click(move |_, window, cx| {
                                            entity_local.update(cx, |this, cx| {
                                                if let Some(s) = this
                                                    .bg_upload_sources
                                                    .iter_mut()
                                                    .find(|s| s.id == sid)
                                                {
                                                    if s.source_type != UploadImportSourceType::Local {
                                                        s.source_type = UploadImportSourceType::Local;
                                                        s.location_input.update(cx, |inp, cx| {
                                                            inp.set_value("", window, cx);
                                                        });
                                                    }
                                                    cx.notify();
                                                }
                                            });
                                        }),
                                    )
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "bg-src-http-{sid}"
                                        )))
                                        .label("HTTP URL")
                                        .with_size(HeroSize::Sm)
                                        .when(!is_local, |b| b.secondary())
                                        .when(is_local, |b| b.ghost())
                                        .on_click(move |_, window, cx| {
                                            entity_http.update(cx, |this, cx| {
                                                if let Some(s) = this
                                                    .bg_upload_sources
                                                    .iter_mut()
                                                    .find(|s| s.id == sid)
                                                {
                                                    if s.source_type != UploadImportSourceType::Http {
                                                        s.source_type = UploadImportSourceType::Http;
                                                        s.location_input.update(cx, |inp, cx| {
                                                            inp.set_value("", window, cx);
                                                        });
                                                    }
                                                    cx.notify();
                                                }
                                            });
                                        }),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .flex_row()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap(px(4.0))
                                            .child(Label::new(if is_local {
                                                "Server path"
                                            } else {
                                                "HTTP URL"
                                            }))
                                            .child(Input::new(&src.location_input)),
                                    )
                                    .child(
                                        div()
                                            .w(px(220.0))
                                            .flex_shrink_0()
                                            .flex()
                                            .flex_col()
                                            .gap(px(4.0))
                                            .child(Label::new("Relative dest path"))
                                            .child(Input::new(&src.dest_path_input)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .justify_start()
                                    .child(
                                        Button::new(SharedString::from(format!("bg-src-opts-{sid}")))
                                            .label(if expanded {
                                                "▾ Hide source options"
                                            } else {
                                                "▸ Source options (exclusions / headers)"
                                            })
                                            .ghost()
                                            .with_size(HeroSize::Sm)
                                            .on_click(move |_, _, cx| {
                                                entity_opts.update(cx, |this, cx| {
                                                    if let Some(s) = this
                                                        .bg_upload_sources
                                                        .iter_mut()
                                                        .find(|s| s.id == sid)
                                                    {
                                                        s.options_expanded = !s.options_expanded;
                                                        cx.notify();
                                                    }
                                                });
                                            }),
                                    ),
                            )
                            .when(expanded, |box_el| {
                                box_el.child(
                                    div()
                                        .w_full()
                                        .pt(px(8.0))
                                        .border_t_1()
                                        .border_color(c.border)
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(4.0))
                                                .child(Label::new("Exclude patterns (comma-separated)"))
                                                .child(Input::new(&src.exclude_input)),
                                        )
                                        .when(!is_local, |d| {
                                            d.child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(4.0))
                                                    .child(Label::new(
                                                        "HTTP headers (Name: Value; …)",
                                                    ))
                                                    .child(Input::new(&src.headers_input)),
                                            )
                                        }),
                                )
                            }),
                    );
                }

                Modal::new("Background upload")
                    .w(px(640.0))
                    .max_w(px(680.0))
                    .description("Import server-local paths or HTTP URLs in the background.")
                    .on_close({
                        let entity = entity.clone();
                        move |_, _, cx| entity.update(cx, |this, cx| {
                            if !this.bg_upload_submitting {
                                this.close_modal(cx);
                            }
                        })
                    })
                    .child(
                        div()
                            .id("bg-upload-modal-scroll")
                            .w_full()
                            .max_h(px(520.0))
                            .overflow_y_scroll()
                            .pr(px(4.0))
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .flex_col()
                                    .gap(px(12.0))
                                    .child(
                                        div()
                                            .w_full()
                                            .flex_shrink_0()
                                            .flex()
                                            .flex_col()
                                            .gap(px(4.0))
                                            .child(Label::new("Destination folder"))
                                            .child(Input::new(&self.bg_upload_dest_input))
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(c.muted)
                                                    .child("Absolute drive path (e.g. /Movies/Incoming) or folder UUID."),
                                            ),
                                    )
                                    .child(sources_col)
                                    .child(
                                        div()
                                            .w_full()
                                            .flex_shrink_0()
                                            .flex()
                                            .flex_row()
                                            .justify_start()
                                            .child(
                                                Button::new("bg-upload-add-source")
                                                    .label("+ Add source")
                                                    .secondary()
                                                    .with_size(HeroSize::Sm)
                                                    .disabled(submitting)
                                                    .on_click(move |_, window, cx| {
                                                        entity_add.update(cx, |this, cx| {
                                                            let next = this.new_bg_upload_source(window, cx);
                                                            this.bg_upload_sources.push(next);
                                                            cx.notify();
                                                        });
                                                    }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .flex_shrink_0()
                                            .rounded(px(12.0))
                                            .border_1()
                                            .border_color(c.border)
                                            .p(px(12.0))
                                            .flex()
                                            .flex_col()
                                            .gap(px(10.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_row()
                                                    .justify_start()
                                                    .child(
                                                        Button::new("bg-upload-adv-toggle")
                                                            .label(if adv_open {
                                                                "▾ Hide advanced settings"
                                                            } else {
                                                                "▸ Show advanced settings"
                                                            })
                                                            .ghost()
                                                            .with_size(HeroSize::Sm)
                                                            .on_click(move |_, _, cx| {
                                                                entity_adv.update(cx, |this, cx| {
                                                                    this.bg_upload_advanced_open =
                                                                        !this.bg_upload_advanced_open;
                                                                    cx.notify();
                                                                });
                                                            }),
                                                    ),
                                            )
                                            .when(adv_open, |adv| {
                                                adv.child(
                                                    div()
                                                        .w_full()
                                                        .flex()
                                                        .flex_row()
                                                        .gap(px(10.0))
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .flex()
                                                                .flex_col()
                                                                .gap(px(4.0))
                                                                .child(Label::new("Min size"))
                                                                .child(Input::new(
                                                                    &self.bg_upload_min_size_input,
                                                                )),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .flex()
                                                                .flex_col()
                                                                .gap(px(4.0))
                                                                .child(Label::new("Max size"))
                                                                .child(Input::new(
                                                                    &self.bg_upload_max_size_input,
                                                                )),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .w_full()
                                                        .flex()
                                                        .flex_row()
                                                        .gap(px(12.0))
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .flex()
                                                                .flex_col()
                                                                .gap(px(4.0))
                                                                .child(Label::new("Chunk size (MiB)"))
                                                                .child(
                                                                    NumberField::new(
                                                                        "bg-upload-chunk-mib",
                                                                        chunk_mib,
                                                                    )
                                                                    .min(64.0)
                                                                    .max(2000.0)
                                                                    .step(64.0)
                                                                    .on_change(move |val, _, cx| {
                                                                        entity_chunk.update(
                                                                            cx,
                                                                            |this, cx| {
                                                                                this.bg_upload_chunk_size_mib =
                                                                                    val.clamp(64.0, 2000.0);
                                                                                cx.notify();
                                                                            },
                                                                        );
                                                                    }),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .flex()
                                                                .flex_col()
                                                                .gap(px(4.0))
                                                                .child(Label::new("Part concurrency"))
                                                                .child(
                                                                    NumberField::new(
                                                                        "bg-upload-part-conc",
                                                                        part_conc,
                                                                    )
                                                                    .min(1.0)
                                                                    .max(16.0)
                                                                    .step(1.0)
                                                                    .on_change(move |val, _, cx| {
                                                                        entity_parts.update(
                                                                            cx,
                                                                            |this, cx| {
                                                                                this.bg_upload_part_concurrency =
                                                                                    val.clamp(1.0, 16.0);
                                                                                cx.notify();
                                                                            },
                                                                        );
                                                                    }),
                                                                ),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .w_full()
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(4.0))
                                                        .child(Label::new(
                                                            "Batch exclusions (comma-separated)",
                                                        ))
                                                        .child(Input::new(&self.bg_upload_exclude_input)),
                                                )
                                                .child(
                                                    div()
                                                        .w_full()
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(4.0))
                                                        .child(Label::new(
                                                            "Default HTTP headers (Name: Value; …)",
                                                        ))
                                                        .child(Input::new(&self.bg_upload_headers_input)),
                                                )
                                                .child(
                                                    Switch::new("bg-upload-encrypt")
                                                        .checked(encryption)
                                                        .label("Encrypt uploaded files")
                                                        .on_change(move |checked, _, cx| {
                                                            entity_enc.update(cx, |this, cx| {
                                                                this.bg_upload_encryption = *checked;
                                                                cx.notify();
                                                            });
                                                        }),
                                                )
                                            }),
                                    )
                                    .when_some(bg_err, |d, err| {
                                        d.child(
                                            div()
                                                .w_full()
                                                .flex_shrink_0()
                                                .text_size(px(12.0))
                                                .text_color(c.danger)
                                                .child(err),
                                        )
                                    }),
                            ),
                    )
                    .footer_child(
                        Button::new("bg-upload-cancel")
                            .label("Cancel")
                            .ghost()
                            .disabled(submitting)
                            .on_click(move |_, _, cx| {
                                entity_close.update(cx, |this, cx| this.close_modal(cx));
                            }),
                    )
                    .footer_child(
                        Button::new("bg-upload-submit")
                            .label(if submitting {
                                "Queueing…"
                            } else {
                                "Queue upload"
                            })
                            .primary()
                            .disabled(submitting)
                            .on_click(move |_, _, cx| {
                                entity_submit.update(cx, |this, cx| {
                                    let dest = this
                                        .bg_upload_dest_input
                                        .read(cx)
                                        .value()
                                        .trim()
                                        .to_string();
                                    if dest.is_empty() {
                                        this.bg_upload_error =
                                            Some("Destination is required.".to_string());
                                        cx.notify();
                                        return;
                                    }
                                    if !dest.starts_with('/') && Uuid::parse_str(&dest).is_err() {
                                        this.bg_upload_error = Some(
                                            "Destination must be an absolute path starting with / or a folder UUID."
                                                .to_string(),
                                        );
                                        cx.notify();
                                        return;
                                    }

                                    let parse_list = |raw: &str| -> Vec<String> {
                                        raw.split(|ch| ch == '\n' || ch == '\r' || ch == ',')
                                            .map(|s| s.trim().to_string())
                                            .filter(|s| !s.is_empty())
                                            .collect()
                                    };
                                    let parse_headers =
                                        |raw: &str| -> Result<HashMap<String, String>, String> {
                                            let mut map = HashMap::new();
                                            for entry in raw.split(|ch| ch == '\n' || ch == '\r' || ch == ';') {
                                                let line = entry.trim();
                                                if line.is_empty() {
                                                    continue;
                                                }
                                                let Some((k, v)) = line.split_once(':') else {
                                                    return Err(format!(
                                                        "Invalid header '{line}' (expected Name: Value)."
                                                    ));
                                                };
                                                let k = k.trim();
                                                let v = v.trim();
                                                if k.is_empty() || v.is_empty() {
                                                    return Err(format!(
                                                        "Invalid header '{line}' (expected Name: Value)."
                                                    ));
                                                }
                                                map.insert(k.to_string(), v.to_string());
                                            }
                                            Ok(map)
                                        };

                                    let mut body_sources = Vec::with_capacity(this.bg_upload_sources.len());
                                    for (idx, src) in this.bg_upload_sources.iter().enumerate() {
                                        let loc = src.location_input.read(cx).value().trim().to_string();
                                        if loc.is_empty() {
                                            this.bg_upload_error = Some(format!(
                                                "Source {} location is required.",
                                                idx + 1
                                            ));
                                            cx.notify();
                                            return;
                                        }
                                        match src.source_type {
                                            UploadImportSourceType::Local => {
                                                if !loc.starts_with('/') {
                                                    this.bg_upload_error = Some(format!(
                                                        "Source {} local path must be absolute (start with /).",
                                                        idx + 1
                                                    ));
                                                    cx.notify();
                                                    return;
                                                }
                                            }
                                            UploadImportSourceType::Http => {
                                                if !(loc.starts_with("http://")
                                                    || loc.starts_with("https://"))
                                                {
                                                    this.bg_upload_error = Some(format!(
                                                        "Source {} must be a valid http:// or https:// URL.",
                                                        idx + 1
                                                    ));
                                                    cx.notify();
                                                    return;
                                                }
                                            }
                                        }
                                        let rel_dest = src
                                            .dest_path_input
                                            .read(cx)
                                            .value()
                                            .trim()
                                            .to_string();
                                        if rel_dest.starts_with('/')
                                            || rel_dest.split('/').any(|seg| seg == "..")
                                        {
                                            this.bg_upload_error = Some(format!(
                                                "Source {} destination path must be relative without '..'.",
                                                idx + 1
                                            ));
                                            cx.notify();
                                            return;
                                        }
                                        let src_headers = match parse_headers(
                                            &src.headers_input.read(cx).value(),
                                        ) {
                                            Ok(h) => h,
                                            Err(e) => {
                                                this.bg_upload_error = Some(e);
                                                cx.notify();
                                                return;
                                            }
                                        };
                                        let src_exclude =
                                            parse_list(&src.exclude_input.read(cx).value());
                                        body_sources.push(UploadImportSource {
                                            type_: src.source_type,
                                            path: (src.source_type
                                                == UploadImportSourceType::Local)
                                                .then_some(loc.clone()),
                                            url: (src.source_type == UploadImportSourceType::Http)
                                                .then_some(loc),
                                            destination_path: (!rel_dest.is_empty())
                                                .then_some(rel_dest),
                                            exclude: src_exclude,
                                            headers: src_headers,
                                        });
                                    }

                                    let default_headers = match parse_headers(
                                        &this.bg_upload_headers_input.read(cx).value(),
                                    ) {
                                        Ok(h) => h,
                                        Err(e) => {
                                            this.bg_upload_error = Some(e);
                                            cx.notify();
                                            return;
                                        }
                                    };
                                    let batch_exclude =
                                        parse_list(&this.bg_upload_exclude_input.read(cx).value());
                                    let min_raw = this
                                        .bg_upload_min_size_input
                                        .read(cx)
                                        .value()
                                        .trim()
                                        .to_string();
                                    let max_raw = this
                                        .bg_upload_max_size_input
                                        .read(cx)
                                        .value()
                                        .trim()
                                        .to_string();
                                    let chunk_bytes = (this
                                        .bg_upload_chunk_size_mib
                                        .clamp(64.0, 2000.0)
                                        as i64)
                                        * 1024
                                        * 1024;
                                    let part_conc = std::num::NonZeroU32::new(
                                        this.bg_upload_part_concurrency.clamp(1.0, 16.0) as u32,
                                    )
                                    .unwrap_or(std::num::NonZeroU32::MIN);

                                    let req = UploadImportRequest {
                                        destination: dest,
                                        sources: body_sources,
                                        headers: default_headers,
                                        exclude: batch_exclude,
                                        min_size: (!min_raw.is_empty()).then_some(min_raw),
                                        max_size: (!max_raw.is_empty()).then_some(max_raw),
                                        part_concurrency: part_conc,
                                        chunk_size: chunk_bytes,
                                        encryption: this.bg_upload_encryption,
                                    };

                                    let api = this.api.clone();
                                    let qc = this.query_client.clone();
                                    this.bg_upload_submitting = true;
                                    this.bg_upload_error = None;
                                    cx.notify();

                                    cx.spawn(async move |this, cx| {
                                        let res = gpui_tanstack::tokio_runtime()
                                            .spawn(async move {
                                                queries::create_upload_import_direct(api, req).await
                                            })
                                            .await;
                                        let _ = this.update(cx, |app, cx| {
                                            app.bg_upload_submitting = false;
                                            match res {
                                                Ok(Ok(_job)) => {
                                                    qc.update(cx, |qc, cx| {
                                                        qc.invalidate_api::<_, teldrive_api::ops::ListJobs>(cx);
                                                        qc.invalidate_api::<_, teldrive_api::ops::GetJobStatistics>(cx);
                                                        qc.invalidate_prefix(&["files"], cx);
                                                    });
                                                    app.close_modal(cx);
                                                    app.set_toast(
                                                        "Background upload queued — track progress in Tasks",
                                                        cx,
                                                    );
                                                }
                                                Ok(Err(err)) => {
                                                    app.bg_upload_error = Some(err.message.clone());
                                                    app.set_toast(
                                                        format!(
                                                            "Failed to queue background upload: {}",
                                                            err.message
                                                        ),
                                                        cx,
                                                    );
                                                    cx.notify();
                                                }
                                                Err(err) => {
                                                    let msg = err.to_string();
                                                    app.bg_upload_error = Some(msg.clone());
                                                    app.set_toast(
                                                        format!(
                                                            "Failed to queue background upload: {msg}"
                                                        ),
                                                        cx,
                                                    );
                                                    cx.notify();
                                                }
                                            }
                                        });
                                    })
                                    .detach();
                                });
                            }),
                    )
                    .into_any_element()
            }
            ActiveModal::PeriodicJobEditor { editing_id } => {
                let is_edit = editing_id.is_some();
                let editing_id_clone = editing_id.clone();
                let submitting = self.pj_submitting;
                let pj_err = self.pj_error.clone();
                let priority = self.pj_priority;
                let max_attempts = self.pj_max_attempts;
                let paused = self.pj_paused;
                let current_cron = self.pj_cron_input.read(cx).value().trim().to_string();
                let selected_template = self.pj_selected_template.clone();

                let api_cat = self.api.clone();
                let catalog_snap = self.query_client.update(cx, |qc, cx| {
                    queries::ensure_periodic_job_catalog(qc, api_cat, cx)
                });
                let templates = catalog_snap
                    .data
                    .as_ref()
                    .map(|cat| cat.templates.clone())
                    .unwrap_or_default();

                let selected_tpl_idx = templates
                    .iter()
                    .position(|t| t.kind == selected_template);

                let entity_tpl_sel = entity.clone();
                let entity_priority = entity.clone();
                let entity_attempts = entity.clone();
                let entity_paused = entity.clone();
                let entity_close = entity.clone();
                let entity_submit = entity.clone();

                let tpl_options: Vec<SharedString> = templates
                    .iter()
                    .map(|tpl| SharedString::from(format!("{} ({})", tpl.label, tpl.kind)))
                    .collect();
                let templates_for_cb = templates.clone();
                let tpl_select = Select::new("pj-template-select", tpl_options)
                    .placeholder(if templates.is_empty() {
                        "No catalog templates available"
                    } else {
                        "Select a template to prefill…"
                    })
                    .selected(selected_tpl_idx)
                    .on_select(move |idx, window, cx| {
                        let idx = *idx;
                        if let Some(tpl) = templates_for_cb.get(idx).cloned() {
                            entity_tpl_sel.update(cx, |this, cx| {
                                this.pj_selected_template = tpl.kind.clone();
                                if !is_edit {
                                    let cur_id = this.pj_id_input.read(cx).value().trim().to_string();
                                    let is_known_default = templates_for_cb
                                        .iter()
                                        .any(|t| t.default_id == cur_id);
                                    if cur_id.is_empty() || is_known_default {
                                        this.pj_id_input.update(cx, |i, cx| {
                                            i.set_value(tpl.default_id.clone(), window, cx);
                                        });
                                    }
                                }
                                this.pj_kind_input.update(cx, |i, cx| {
                                    i.set_value(tpl.kind.clone(), window, cx);
                                });
                                let args_json = serde_json::to_string(&tpl.default_args)
                                    .unwrap_or_else(|_| "{}".to_string());
                                this.pj_args_input.update(cx, |i, cx| {
                                    i.set_value(args_json, window, cx);
                                });
                                this.pj_queue_input.update(cx, |i, cx| {
                                    i.set_value(tpl.default_queue.clone(), window, cx);
                                });
                                this.pj_cron_input.update(cx, |i, cx| {
                                    i.set_value(tpl.recommended_cron.clone(), window, cx);
                                });
                                this.pj_error = None;
                                cx.notify();
                            });
                        }
                    });

                let selected_tpl_desc = selected_tpl_idx
                    .and_then(|idx| templates.get(idx))
                    .map(|t| t.description.clone());

                let presets: [(&'static str, &'static str, &'static str); 5] = [
                    ("pj-preset-hourly", "Hourly", "0 * * * *"),
                    ("pj-preset-2h", "Every 2h", "0 */2 * * *"),
                    ("pj-preset-6h", "Every 6h", "0 */6 * * *"),
                    ("pj-preset-daily", "Daily", "0 0 * * *"),
                    ("pj-preset-weekly", "Weekly", "0 0 * * 0"),
                ];

                let mut preset_row = div()
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(6.0));
                for (btn_id, label, expr) in presets {
                    let is_active = current_cron == expr;
                    let entity_preset = entity.clone();
                    let btn = Button::new(btn_id)
                        .label(label)
                        .with_size(HeroSize::Sm)
                        .on_click(move |_, window, cx| {
                            entity_preset.update(cx, |this, cx| {
                                this.pj_cron_input.update(cx, |i, cx| {
                                    i.set_value(expr.to_string(), window, cx);
                                });
                                cx.notify();
                            });
                        });
                    preset_row = preset_row.child(if is_active {
                        btn.primary()
                    } else {
                        btn.secondary()
                    });
                }

                Modal::new(if is_edit {
                    "Edit periodic job"
                } else {
                    "New periodic job"
                })
                .description(if is_edit {
                    "Update schedule, queue, retries, or arguments."
                } else {
                    "Create a recurring background job from a template or custom kind."
                })
                .w(px(640.0))
                .max_w(px(680.0))
                .on_close({
                    let entity = entity.clone();
                    move |_, _, cx| {
                        entity.update(cx, |this, cx| this.close_modal(cx));
                    }
                })
                .child(
                    div()
                        .id("pj-editor-scroll")
                        .w_full()
                        .max_h(px(540.0))
                        .overflow_y_scroll()
                        .child(
                            div()
                                .w_full()
                                .flex_shrink_0()
                                .flex()
                                .flex_col()
                                .gap(px(14.0))
                                .child(
                                    div()
                                        .w_full()
                                        .flex_shrink_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(Label::new("Template"))
                                        .child(tpl_select)
                                        .when_some(selected_tpl_desc, |d, desc| {
                                            d.child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(c.muted)
                                                    .child(desc),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .flex_shrink_0()
                                        .flex()
                                        .flex_row()
                                        .gap(px(12.0))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .gap(px(4.0))
                                                .child(Label::new("Job ID"))
                                                .child(
                                                    Input::new(&self.pj_id_input)
                                                        .disabled(is_edit),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .gap(px(4.0))
                                                .child(Label::new("Job kind"))
                                                .child(Input::new(&self.pj_kind_input)),
                                        ),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .flex_shrink_0()
                                        .rounded(px(12.0))
                                        .border_1()
                                        .border_color(c.border)
                                        .bg(c.surface_secondary)
                                        .p(px(12.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(c.foreground)
                                                .child("Schedule"),
                                        )
                                        .child(preset_row)
                                        .child(
                                            div()
                                                .w_full()
                                                .flex_shrink_0()
                                                .flex()
                                                .flex_row()
                                                .gap(px(12.0))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(4.0))
                                                        .child(Label::new("Cron expression"))
                                                        .child(Input::new(&self.pj_cron_input)),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(4.0))
                                                        .child(Label::new("Timezone"))
                                                        .child(Input::new(&self.pj_timezone_input)),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .flex_shrink_0()
                                        .flex()
                                        .flex_row()
                                        .gap(px(12.0))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .gap(px(4.0))
                                                .child(Label::new("Queue"))
                                                .child(Input::new(&self.pj_queue_input)),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .gap(px(4.0))
                                                .child(Label::new("Priority (1–4)"))
                                                .child(
                                                    NumberField::new("pj-priority", priority)
                                                        .min(1.0)
                                                        .max(4.0)
                                                        .step(1.0)
                                                        .on_change(move |v, _, cx| {
                                                            entity_priority.update(cx, |this, cx| {
                                                                this.pj_priority =
                                                                    v.round().clamp(1.0, 4.0);
                                                                cx.notify();
                                                            });
                                                        }),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .gap(px(4.0))
                                                .child(Label::new("Max attempts"))
                                                .child(
                                                    NumberField::new(
                                                        "pj-max-attempts",
                                                        max_attempts,
                                                    )
                                                    .min(1.0)
                                                    .max(1000.0)
                                                    .step(1.0)
                                                    .on_change(move |v, _, cx| {
                                                        entity_attempts.update(cx, |this, cx| {
                                                            this.pj_max_attempts =
                                                                v.round().clamp(1.0, 1000.0);
                                                            cx.notify();
                                                        });
                                                    }),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .flex_shrink_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(Label::new("Tags (comma-separated)"))
                                        .child(Input::new(&self.pj_tags_input)),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .flex_shrink_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(Label::new("Arguments (JSON object)"))
                                        .child(Input::new(&self.pj_args_input)),
                                )
                                .when(!is_edit, |d| {
                                    d.child(
                                        Switch::new("pj-create-paused")
                                            .checked(paused)
                                            .label("Create paused")
                                            .on_change(move |checked, _, cx| {
                                                entity_paused.update(cx, |this, cx| {
                                                    this.pj_paused = *checked;
                                                    cx.notify();
                                                });
                                            }),
                                    )
                                })
                                .when_some(pj_err, |d, err| {
                                    d.child(
                                        div()
                                            .w_full()
                                            .flex_shrink_0()
                                            .text_size(px(12.0))
                                            .text_color(c.danger)
                                            .child(err),
                                    )
                                }),
                        ),
                )
                .footer_child(
                    Button::new("pj-editor-cancel")
                        .label("Cancel")
                        .ghost()
                        .disabled(submitting)
                        .on_click(move |_, _, cx| {
                            entity_close.update(cx, |this, cx| this.close_modal(cx));
                        }),
                )
                .footer_child(
                    Button::new("pj-editor-submit")
                        .label(if submitting {
                            if is_edit { "Saving…" } else { "Creating…" }
                        } else if is_edit {
                            "Save changes"
                        } else {
                            "Create job"
                        })
                        .primary()
                        .disabled(submitting)
                        .on_click(move |_, _, cx| {
                            let editing_id_submit = editing_id_clone.clone();
                            entity_submit.update(cx, |this, cx| {
                                let id = this.pj_id_input.read(cx).value().trim().to_string();
                                let kind = this.pj_kind_input.read(cx).value().trim().to_string();
                                let cron = this.pj_cron_input.read(cx).value().trim().to_string();
                                let tz_raw =
                                    this.pj_timezone_input.read(cx).value().trim().to_string();
                                let timezone = if tz_raw.is_empty() {
                                    "UTC".to_string()
                                } else {
                                    tz_raw
                                };
                                let queue_raw =
                                    this.pj_queue_input.read(cx).value().trim().to_string();
                                let queue = if queue_raw.is_empty() {
                                    "cron".to_string()
                                } else {
                                    queue_raw
                                };
                                let tags: Vec<String> = this
                                    .pj_tags_input
                                    .read(cx)
                                    .value()
                                    .split(',')
                                    .map(|s| s.trim().to_string())
                                    .filter(|s| !s.is_empty())
                                    .collect();
                                let args_raw =
                                    this.pj_args_input.read(cx).value().trim().to_string();
                                let args_text = if args_raw.is_empty() {
                                    "{}".to_string()
                                } else {
                                    args_raw
                                };

                                if editing_id_submit.is_none() && id.is_empty() {
                                    this.pj_error = Some("Job ID is required.".to_string());
                                    cx.notify();
                                    return;
                                }
                                if kind.is_empty() {
                                    this.pj_error = Some("Job kind is required.".to_string());
                                    cx.notify();
                                    return;
                                }
                                if cron.is_empty() {
                                    this.pj_error =
                                        Some("Cron expression is required.".to_string());
                                    cx.notify();
                                    return;
                                }

                                let args_map =
                                    match serde_json::from_str::<serde_json::Value>(&args_text) {
                                        Ok(serde_json::Value::Object(map)) => map,
                                        Ok(_) => {
                                            this.pj_error = Some(
                                                "Arguments must be a valid JSON object ({…})."
                                                    .to_string(),
                                            );
                                            cx.notify();
                                            return;
                                        }
                                        Err(e) => {
                                            this.pj_error =
                                                Some(format!("Invalid JSON arguments: {e}"));
                                            cx.notify();
                                            return;
                                        }
                                    };

                                let priority_i32 = this.pj_priority.round().clamp(1.0, 4.0) as i32;
                                let max_attempts_i32 =
                                    this.pj_max_attempts.round().clamp(1.0, 1000.0) as i32;
                                let paused_val = this.pj_paused;
                                let api = this.api.clone();
                                let qc = this.query_client.clone();
                                this.pj_submitting = true;
                                this.pj_error = None;
                                cx.notify();

                                cx.spawn(async move |this, cx| {
                                    let is_updating = editing_id_submit.is_some();
                                    let res = gpui_tanstack::tokio_runtime()
                                        .spawn(async move {
                                            if let Some(target_id) = editing_id_submit {
                                                let body = PeriodicJobUpdate {
                                                    args: args_map,
                                                    cron_expression: cron,
                                                    cron_timezone: timezone,
                                                    kind,
                                                    max_attempts: max_attempts_i32,
                                                    paused: None,
                                                    priority: priority_i32,
                                                    queue,
                                                    tags,
                                                };
                                                queries::update_periodic_job_direct(
                                                    api, target_id, body,
                                                )
                                                .await
                                            } else {
                                                let body = PeriodicJobCreate {
                                                    args: args_map,
                                                    cron_expression: cron,
                                                    cron_timezone: timezone,
                                                    id,
                                                    kind,
                                                    max_attempts: max_attempts_i32,
                                                    paused: Some(paused_val),
                                                    priority: priority_i32,
                                                    queue,
                                                    tags,
                                                };
                                                queries::create_periodic_job_direct(api, body).await
                                            }
                                        })
                                        .await;

                                    let _ = this.update(cx, |app, cx| {
                                        app.pj_submitting = false;
                                        match res {
                                            Ok(Ok(saved)) => {
                                                qc.update(cx, |qc, cx| {
                                                    qc.invalidate_api::<_, teldrive_api::ops::ListPeriodicJobs>(cx);
                                                });
                                                app.close_modal(cx);
                                                let msg = if is_updating {
                                                    format!("Updated periodic job {}", saved.id)
                                                } else {
                                                    format!("Created periodic job {}", saved.id)
                                                };
                                                app.set_toast(msg, cx);
                                            }
                                            Ok(Err(err)) => {
                                                app.pj_error = Some(err.message.clone());
                                                app.set_toast(
                                                    format!(
                                                        "Failed to save periodic job: {}",
                                                        err.message
                                                    ),
                                                    cx,
                                                );
                                                cx.notify();
                                            }
                                            Err(err) => {
                                                let msg = err.to_string();
                                                app.pj_error = Some(msg.clone());
                                                app.set_toast(
                                                    format!("Failed to save periodic job: {msg}"),
                                                    cx,
                                                );
                                                cx.notify();
                                            }
                                        }
                                    });
                                })
                                .detach();
                            });
                        }),
                )
                .into_any_element()
            }
        });

        let toaster_el = self.build_toaster(is_dark);
        let preview_overlay = preview::render_preview_overlay(self, window, cx);


        let app_titlebar = titlebar::render_titlebar(route_page_title(&current_route), window, cx);

        div()
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .font_family(FONT_SANS)
            .bg(c.background)
            .text_color(c.foreground)
            .flex()
            .flex_col()
            .on_action(cx.listener(Self::on_focus_search))
            .on_action(cx.listener(Self::on_navigate_up))
            .on_action(cx.listener(Self::on_navigate_back))
            .on_action(cx.listener(Self::on_navigate_forward))
            .on_action(cx.listener(Self::on_refresh_route))
            .on_action(cx.listener(|this, _: &DismissOverlay, window, cx| {
                if this.preview.is_none() && this.active_modal.is_none() {
                    this.dismiss_top_overlay(window, cx);
                }
            }))
            .on_action(|_: &CloseWindow, window, _cx| window.remove_window())
            .on_action(|_: &MinimizeWindow, window, _cx| window.minimize_window())
            .on_action(|_: &ZoomWindow, window, _cx| window.zoom_window())
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if preview::handle_preview_key_down(this, event, window, cx) {
                    return;
                }
                // File-browser shortcuts (only when no modal is open and no text input is focused)
                if this.active_modal.is_some()
                    || this.search_input.focus_handle(cx).is_focused(window)
                    || this.modal_input.focus_handle(cx).is_focused(window)
                    || this.share_password_input.focus_handle(cx).is_focused(window)
                    || this.tasks_search_input.focus_handle(cx).is_focused(window)
                    || this.settings_users_search.focus_handle(cx).is_focused(window)
                    || this.settings_channel_name.focus_handle(cx).is_focused(window)
                    || this.settings_bot_tokens.focus_handle(cx).is_focused(window)
                    || this.settings_api_key_name.focus_handle(cx).is_focused(window)
                {
                    return;
                }
                let ctrl = event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
                let key = event.keystroke.key.as_str();
                match (ctrl, key) {
                    (true, "a") => {
                        if let TeldriveRoute::Files(ref fs) = this.router.read(cx).current().clone() {
                            let scope_key = queries::keys::files(&fs.scope_key());
                            let snap = this
                                .query_client
                                .read(cx)
                                .get_snapshot::<teldrive_api::types::ListFilesResponse>(
                                    &scope_key,
                                    std::time::Duration::from_secs(3600),
                                );
                            if let Some(resp) = snap.data {
                                for f in &resp.items {
                                    let id_s = f.id.to_string();
                                    this.selected_ids.insert(id_s.clone());
                                    this.selected_files_meta.insert(id_s, (f.name.clone(), f.kind));
                                }
                                cx.notify();
                            }
                        }
                    }
                    (true, "c") if !this.selected_ids.is_empty() => {
                        this.set_clipboard(ClipboardMode::Copy, cx);
                    }
                    (true, "x") if !this.selected_ids.is_empty() => {
                        this.set_clipboard(ClipboardMode::Cut, cx);
                    }
                    (true, "v") if this.clipboard.is_some() => {
                        if let TeldriveRoute::Files(ref fs) = this.router.read(cx).current().clone() {
                            let path = fs.path.clone();
                            let parent_id = fs.parent_id;
                            this.paste_clipboard(&path, parent_id, cx);
                        }
                    }
                    (false, "delete") if !this.selected_ids.is_empty() => {
                        let ids: Vec<String> = this.selected_ids.iter().cloned().collect();
                        this.active_modal = Some(ActiveModal::ConfirmTrash { ids });
                        cx.notify();
                    }
                    (false, "f2") if this.selected_ids.len() == 1 => {
                        if let Some(id) = this.selected_ids.iter().next().cloned() {
                            let cur_name = this
                                .selected_files_meta
                                .get(&id)
                                .map(|(n, _)| n.clone())
                                .unwrap_or_default();
                            this.open_rename_modal(id, cur_name, window, cx);
                        }
                    }
                    (false, "backspace") => {
                        this.on_navigate_up(&NavigateUp, window, cx);
                    }
                    _ => {}
                }
            }))
            .on_drop::<gpui::ExternalPaths>(cx.listener(|this, paths: &gpui::ExternalPaths, _, cx| {
                let list: Vec<std::path::PathBuf> = paths.paths().to_vec();
                if !list.is_empty() {
                    let parent_id = match this.router.read(cx).current() {
                        TeldriveRoute::Files(fs) => fs.parent_id,
                        _ => None,
                    };
                    transfers::start_upload_paths(this, list, parent_id, cx);
                }
            }))
            .when_some(app_titlebar, |root, bar| root.child(bar))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .when_some(desktop_sidebar_opt, |row, sb| row.child(sb))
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
                    ),
            )
            .when_some(mobile_drawer, |d, m| d.child(m))
            .when_some(modal_el, |d, m| d.child(m))
            .when_some(preview_overlay, |d, p| d.child(p))
            .when_some(transfers::render_transfer_shelf(self, cx), |d, shelf| {
                d.child(shelf)
            })
            .child(toaster_el)
            .when_some(titlebar::render_resize_handles(window), |d, h| d.child(h))
            .into_any_element()
    }
}

fn mutation_toast_labels(name: &str) -> (&'static str, &'static str) {
    match name {
        "create_folder" => ("Folder created", "Create folder"),
        "trash_file" | "bulk_trash_files" => ("Moved to trash", "Move to trash"),
        "restore_file" => ("Restored from trash", "Restore from trash"),
        "purge_file" => ("Permanently deleted", "Delete permanently"),
        "clean_trash" => ("Trash emptied", "Empty trash"),
        "update_file" => ("Renamed successfully", "Rename"),
        "bookmark_files" => ("Added to bookmarks", "Bookmark"),
        "remove_file_bookmarks" => ("Removed from bookmarks", "Remove bookmark"),
        "bulk_move_files" => ("Moved successfully", "Move"),
        "copy_files" => ("Copied successfully", "Copy"),
        "revoke_share" => ("Share link revoked", "Revoke share"),
        "create_file_access_grant" => ("Access granted", "Grant access"),
        "revoke_file_access_grant" => ("Access revoked", "Revoke access"),
        "retry_job" => ("Task queued for retry", "Retry task"),
        "cancel_job" => ("Task cancelled", "Cancel task"),
        "delete_job" => ("Task deleted", "Delete task"),
        "purge_jobs" => ("Tasks purged", "Purge tasks"),
        "pause_job_queue" => ("Queue paused", "Pause queue"),
        "resume_job_queue" => ("Queue resumed", "Resume queue"),
        "update_admin_user" => ("User updated", "Update user"),
        "create_channel" => ("Channel created", "Create channel"),
        "select_channel" => ("Active channel updated", "Select channel"),
        "delete_channel" => ("Channel deleted", "Delete channel"),
        "create_bots" => ("Worker bot(s) added", "Add bots"),
        "provision_bots" => ("Bots provisioned", "Provision bots"),
        "delete_bot" => ("Bot removed", "Remove bot"),
        "revoke_session" => ("Session revoked", "Revoke session"),
        "revoke_api_key" => ("API key revoked", "Revoke API key"),
        "run_periodic_job" => ("Periodic job triggered", "Run periodic job"),
        "pause_periodic_job" => ("Periodic job paused", "Pause periodic job"),
        "resume_periodic_job" => ("Periodic job resumed", "Resume periodic job"),
        "delete_periodic_job" => ("Periodic job deleted", "Delete periodic job"),
        "reset_periodic_jobs" => ("Periodic jobs reset", "Reset periodic jobs"),
        _ => ("Action completed", "Action"),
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

fn clamp_window_rect_to_display(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    display_bounds: Bounds<gpui::Pixels>,
) -> Bounds<gpui::Pixels> {
    let dw = f32::from(display_bounds.size.width).max(640.0);
    let dh = f32::from(display_bounds.size.height).max(480.0);
    let dx = f32::from(display_bounds.origin.x);
    let dy = f32::from(display_bounds.origin.y);

    let clamped_w = w.clamp(640.0, dw);
    let clamped_h = h.clamp(480.0, dh);
    let min_x = dx - clamped_w + 120.0;
    let max_x = dx + dw - 120.0;
    let min_y = dy;
    let max_y = (dy + dh - 64.0).max(dy);

    Bounds::new(
        point(px(x.clamp(min_x, max_x)), px(y.clamp(min_y, max_y))),
        size(px(clamped_w), px(clamped_h)),
    )
}

fn resolve_initial_window_bounds(
    cli_size: Option<(f32, f32)>,
    saved: Option<prefs::SavedWindowState>,
    cx: &App,
) -> (WindowBounds, Option<DisplayId>) {
    if let Some((w, h)) = cli_size {
        let bounds = Bounds::centered(None, size(px(w.max(640.0)), px(h.max(480.0))), cx);
        return (WindowBounds::Windowed(bounds), None);
    }

    if let Some(st) = saved {
        if st.x.is_finite()
            && st.y.is_finite()
            && st.width.is_finite()
            && st.height.is_finite()
        {
            let w = st.width.max(640.0);
            let h = st.height.max(480.0);
            let displays = cx.displays();
            let matched_display = st
                .display_id
                .and_then(|id| displays.iter().find(|d| u64::from(d.id()) == id).cloned())
                .or_else(|| {
                    displays.iter().find(|d| {
                        let b = d.bounds();
                        let bx = f32::from(b.origin.x);
                        let by = f32::from(b.origin.y);
                        let bw = f32::from(b.size.width);
                        let bh = f32::from(b.size.height);
                        st.x + w > bx + 64.0
                            && st.x < bx + bw - 64.0
                            && st.y + 34.0 > by
                            && st.y < by + bh - 48.0
                    })
                    .cloned()
                });

            let (bounds, display_id) = if let Some(display) = matched_display {
                let b = clamp_window_rect_to_display(st.x, st.y, w, h, display.bounds());
                (b, Some(display.id()))
            } else {
                (Bounds::centered(None, size(px(w), px(h)), cx), None)
            };

            let wb = match st.mode {
                prefs::SavedWindowMode::Windowed => WindowBounds::Windowed(bounds),
                prefs::SavedWindowMode::Maximized => WindowBounds::Maximized(bounds),
                prefs::SavedWindowMode::Fullscreen => WindowBounds::Fullscreen(bounds),
            };
            return (wb, display_id);
        }
    }

    let bounds = Bounds::centered(None, size(px(1360.0), px(860.0)), cx);
    (WindowBounds::Windowed(bounds), None)
}

#[derive(Clone)]
struct LaunchConfig {
    initial_route: TeldriveRoute,
    start_demo: bool,
    cli_dark: bool,
    cli_light: bool,
    cli_size: Option<(f32, f32)>,
    open_menu: Option<String>,
}

fn open_main_window(cfg: LaunchConfig, cx: &mut App) {
    let saved_prefs = prefs::load();
    let initial_theme_choice = if cfg.cli_dark {
        ThemeChoice::Dark
    } else if cfg.cli_light {
        ThemeChoice::Light
    } else {
        saved_prefs.theme
    };
    let (window_bounds, display_id) =
        resolve_initial_window_bounds(cfg.cli_size, saved_prefs.window_state, cx);
    let options = WindowOptions {
        window_bounds: Some(window_bounds),
        display_id,
        window_min_size: Some(size(px(640.0), px(480.0))),
        app_id: Some("io.github.tgdrive.teldrive".into()),
        titlebar: Some(TitlebarOptions {
            title: Some("Teldrive".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(12.0), px(10.0))),
        }),
        ..Default::default()
    };
    let open_menu = cfg.open_menu.clone();
    let initial_route = cfg.initial_route.clone();
    let start_demo = cfg.start_demo;
    gpui_kit::open_window(options, cx, move |window, cx| {
        let open_menu = open_menu.clone();
        cx.new(|cx| {
            let mut app = TeldriveApp::new(
                initial_route.clone(),
                start_demo,
                initial_theme_choice,
                saved_prefs.clone(),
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
}

fn main() {
    // Filter out `-psn_*` process serial number arguments injected by macOS Finder launches.
    let args: Vec<String> = std::env::args()
        .filter(|a| !a.starts_with("-psn_"))
        .collect();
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
    let cli_size = args
        .iter()
        .find_map(|a| a.strip_prefix("--size="))
        .and_then(|s| s.split_once('x'))
        .and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?)));
    let open_menu = args
        .iter()
        .find_map(|a| a.strip_prefix("--open-menu="))
        .map(str::to_string);

    let launch_cfg = LaunchConfig {
        initial_route,
        start_demo,
        cli_dark,
        cli_light,
        cli_size,
        open_menu,
    };

    let reopen_cfg = LaunchConfig {
        open_menu: None,
        ..launch_cfg.clone()
    };

    let app = gpui_kit::application().with_assets(assets::TeldriveAssets);
    app.on_reopen(move |cx: &mut App| {
        if cx.windows().is_empty() {
            open_main_window(reopen_cfg.clone(), cx);
        } else {
            cx.activate(true);
        }
    });

    app.run(move |cx: &mut App| {
        assets::register_fonts(cx);
        gpui_base::init(cx);
        heroui_tokens::init(cx);
        // Apply Teldrive's exact OKLCH theme overrides (`globals.css`) on top of HeroUI v3.
        theme::apply_teldrive_theme(start_dark, cx);

        cx.on_action(|_: &Quit, cx: &mut App| cx.quit());
        #[cfg(target_os = "macos")]
        {
            cx.on_action(|_: &Hide, cx: &mut App| cx.hide());
            cx.on_action(|_: &HideOthers, cx: &mut App| cx.hide_other_apps());
            cx.on_action(|_: &ShowAll, cx: &mut App| cx.unhide_other_apps());
        }

        let mut bindings = vec![
            KeyBinding::new(
                if cfg!(target_os = "macos") { "cmd-k" } else { "ctrl-k" },
                FocusSearch,
                None,
            ),
            KeyBinding::new(
                if cfg!(target_os = "macos") { "cmd-q" } else { "ctrl-q" },
                Quit,
                None,
            ),
            KeyBinding::new("alt-up", NavigateUp, None),
            KeyBinding::new("alt-left", NavigateBack, None),
            KeyBinding::new("alt-right", NavigateForward, None),
            KeyBinding::new(
                if cfg!(target_os = "macos") { "cmd-r" } else { "ctrl-r" },
                RefreshRoute,
                None,
            ),
            KeyBinding::new("f5", RefreshRoute, None),
            KeyBinding::new("escape", DismissOverlay, None),
        ];
        if cfg!(target_os = "macos") {
            bindings.extend([
                KeyBinding::new("cmd-[", NavigateBack, None),
                KeyBinding::new("cmd-]", NavigateForward, None),
                KeyBinding::new("cmd-h", Hide, None),
                KeyBinding::new("cmd-alt-h", HideOthers, None),
                KeyBinding::new("cmd-w", CloseWindow, None),
                KeyBinding::new("cmd-m", MinimizeWindow, None),
            ]);
        }
        cx.bind_keys(bindings);

        #[cfg(target_os = "macos")]
        cx.set_menus(vec![
            Menu {
                name: "Teldrive".into(),
                disabled: false,
                items: vec![
                    MenuItem::action("Hide Teldrive", Hide),
                    MenuItem::action("Hide Others", HideOthers),
                    MenuItem::action("Show All", ShowAll),
                    MenuItem::separator(),
                    MenuItem::action("Quit Teldrive", Quit),
                ],
            },
            Menu {
                name: "Edit".into(),
                disabled: false,
                items: vec![
                    MenuItem::os_action("Cut", gpui_base::input::Cut, OsAction::Cut),
                    MenuItem::os_action("Copy", gpui_base::input::Copy, OsAction::Copy),
                    MenuItem::os_action("Paste", gpui_base::input::Paste, OsAction::Paste),
                    MenuItem::separator(),
                    MenuItem::os_action(
                        "Select All",
                        gpui_base::input::SelectAll,
                        OsAction::SelectAll,
                    ),
                ],
            },
            Menu {
                name: "Window".into(),
                disabled: false,
                items: vec![
                    MenuItem::action("Close Window", CloseWindow),
                    MenuItem::action("Minimize", MinimizeWindow),
                    MenuItem::action("Zoom", ZoomWindow),
                ],
            },
        ]);

        open_main_window(launch_cfg.clone(), cx);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::WindowAppearance;

    #[test]
    fn resolve_dark_respects_system_appearance() {
        assert!(theme::resolve_dark(ThemeChoice::Dark, WindowAppearance::Light));
        assert!(!theme::resolve_dark(ThemeChoice::Light, WindowAppearance::Dark));
        assert!(theme::resolve_dark(ThemeChoice::System, WindowAppearance::Dark));
        assert!(theme::resolve_dark(
            ThemeChoice::System,
            WindowAppearance::VibrantDark
        ));
        assert!(!theme::resolve_dark(
            ThemeChoice::System,
            WindowAppearance::Light
        ));
        assert!(!theme::resolve_dark(
            ThemeChoice::System,
            WindowAppearance::VibrantLight
        ));
    }

    #[test]
    fn clamp_window_rect_keeps_titlebar_on_display() {
        let display = Bounds::new(point(px(0.0), px(0.0)), size(px(1920.0), px(1080.0)));
        let clamped = clamp_window_rect_to_display(-5000.0, -200.0, 400.0, 300.0, display);
        assert!(f32::from(clamped.size.width) >= 640.0);
        assert!(f32::from(clamped.size.height) >= 480.0);
        assert!(f32::from(clamped.origin.y) >= 0.0);
        assert!(f32::from(clamped.origin.x) + f32::from(clamped.size.width) >= 120.0);
    }
}
