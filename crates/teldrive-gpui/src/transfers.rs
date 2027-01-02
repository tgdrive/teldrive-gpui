//! Native Download & Multipart Upload manager + floating Transfer Shelf UI.
//!
//! Replaces stubbed upload/download toasts with real streaming HTTP downloads to disk,
//! multipart uploads (files, recursive folders, and drag-and-drop), and a collapsible
//! bottom-right progress shelf matching Teldrive Web's `upload-shelf.tsx`.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use gpui::{div, prelude::*, px, AnyElement, Context, SharedString};
use heroui_components::{
    ActiveHeroTheme as _, Button, ButtonVariant, Card, HeroSize, Sizable as _,
};
use teldrive_api::types::{
    FolderCreateRequest, FolderCreateRequestName, NameConflictPolicy, UploadCreateRequest,
    UploadCreateRequestName,
};
use teldrive_api::TeldriveApi;
use uuid::Uuid;

use crate::assets::{icon_svg, icons};
use crate::format::format_bytes;
use crate::{theme, TeldriveApp};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferKind {
    Upload,
    Download,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransferStatus {
    Running,
    Completed,
    Cancelled,
    Failed(String),
}

#[derive(Clone)]
pub struct TransferItem {
    pub id: Uuid,
    pub kind: TransferKind,
    pub name: String,
    pub dest_path: Option<PathBuf>,
    pub transferred: Arc<AtomicU64>,
    pub total: Arc<AtomicU64>,
    pub status: TransferStatus,
    pub cancel: Arc<AtomicBool>,
}

impl TransferItem {
    pub fn progress_fraction(&self) -> f32 {
        let total = self.total.load(Ordering::Relaxed);
        let done = self.transferred.load(Ordering::Relaxed);
        if total == 0 {
            if self.status == TransferStatus::Completed {
                1.0
            } else {
                0.0
            }
        } else {
            (done as f32 / total as f32).clamp(0.0, 1.0)
        }
    }
}

/// Choose a unique destination path inside `dir` for `file_name` (appending ` (1)`, ` (2)`, …).
fn unique_dest_path(dir: &Path, file_name: &str) -> PathBuf {
    let clean = Path::new(file_name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("download");
    let candidate = dir.join(clean);
    if !candidate.exists() {
        return candidate;
    }
    let stem = Path::new(clean)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(clean);
    let ext = Path::new(clean).extension().and_then(|s| s.to_str());
    for n in 1..10_000 {
        let next = match ext {
            Some(e) => dir.join(format!("{stem} ({n}).{e}")),
            None => dir.join(format!("{stem} ({n})")),
        };
        if !next.exists() {
            return next;
        }
    }
    dir.join(format!("{clean}.{}", Uuid::new_v4()))
}

fn guess_mime_type(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let mime = match ext.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "avi" => "video/x-msvideo",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "m4a" => "audio/mp4",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "epub" => "application/epub+zip",
        "zip" => "application/zip",
        "gz" | "tgz" => "application/gzip",
        "tar" => "application/x-tar",
        "7z" => "application/x-7z-compressed",
        "json" => "application/json",
        "txt" | "md" | "rs" | "ts" | "tsx" | "js" | "py" | "go" | "toml" | "yaml" | "yml" => {
            "text/plain"
        }
        _ => "application/octet-stream",
    };
    Some(mime.to_string())
}

fn conflict_policy_from_pref(pref: &str) -> NameConflictPolicy {
    match pref {
        "overwrite" | "replace" => NameConflictPolicy::Replace,
        "skip" => NameConflictPolicy::Fail,
        _ => NameConflictPolicy::Rename,
    }
}

/// Start a native streaming download of `file_id` (`file_name`) into the user's Downloads folder.
pub fn start_download(
    app: &mut TeldriveApp,
    file_id: Uuid,
    file_name: String,
    expected_size: Option<i64>,
    cx: &mut Context<TeldriveApp>,
) {
    let downloads_dir = crate::prefs::default_downloads_dir();
    let dest = unique_dest_path(&downloads_dir, &file_name);
    let transfer_id = Uuid::new_v4();
    let transferred = Arc::new(AtomicU64::new(0));
    let total = Arc::new(AtomicU64::new(expected_size.unwrap_or(0).max(0) as u64));
    let cancel = Arc::new(AtomicBool::new(false));

    app.transfers.insert(
        0,
        TransferItem {
            id: transfer_id,
            kind: TransferKind::Download,
            name: file_name.clone(),
            dest_path: Some(dest.clone()),
            transferred: transferred.clone(),
            total: total.clone(),
            status: TransferStatus::Running,
            cancel: cancel.clone(),
        },
    );
    app.transfer_shelf_open = true;
    ensure_transfer_poll_loop(app, cx);
    app.set_toast(format!("Downloading {file_name}…"), cx);

    let api = app.api.clone();
    let dest_for_task = dest.clone();
    cx.spawn(async move |this, cx| {
        let transferred_cb = transferred.clone();
        let total_cb = total.clone();
        let fname = file_name.clone();
        let res = gpui_tanstack::tokio_runtime()
            .spawn(async move {
                api.download_file_to_path(
                    file_id,
                    &fname,
                    &dest_for_task,
                    cancel,
                    move |done, tot| {
                        transferred_cb.store(done, Ordering::Relaxed);
                        if let Some(t) = tot {
                            total_cb.store(t, Ordering::Relaxed);
                        }
                    },
                )
                .await
            })
            .await;

        let _ = this.update(cx, |app, cx| {
            if let Some(item) = app.transfers.iter_mut().find(|t| t.id == transfer_id) {
                match res {
                    Ok(Ok(bytes)) => {
                        item.transferred.store(bytes, Ordering::Relaxed);
                        if item.total.load(Ordering::Relaxed) == 0 {
                            item.total.store(bytes, Ordering::Relaxed);
                        }
                        item.status = TransferStatus::Completed;
                        app.set_toast(
                            format!("Saved {} to {}", file_name, dest.display()),
                            cx,
                        );
                    }
                    Ok(Err(e)) if e.message == "Cancelled" => {
                        item.status = TransferStatus::Cancelled;
                        app.set_toast(format!("Cancelled download: {file_name}"), cx);
                    }
                    Ok(Err(e)) => {
                        item.status = TransferStatus::Failed(e.message.clone());
                        app.set_toast(format!("Download failed: {}", e.message), cx);
                    }
                    Err(e) => {
                        item.status = TransferStatus::Failed(e.to_string());
                        app.set_toast(format!("Download failed: {e}"), cx);
                    }
                }
            }
            cx.notify();
        });
    })
    .detach();
}

/// Start a native streaming download of a public share file into the user's Downloads folder,
/// passing an optional `X-Share-Password` header for password-protected shares.
pub fn start_public_share_download(
    app: &mut TeldriveApp,
    token: String,
    nested_file_id: Option<Uuid>,
    file_name: String,
    password: Option<String>,
    expected_size: Option<i64>,
    cx: &mut Context<TeldriveApp>,
) {
    let downloads_dir = crate::prefs::default_downloads_dir();
    let dest = unique_dest_path(&downloads_dir, &file_name);
    let transfer_id = Uuid::new_v4();
    let transferred = Arc::new(AtomicU64::new(0));
    let total = Arc::new(AtomicU64::new(expected_size.unwrap_or(0).max(0) as u64));
    let cancel = Arc::new(AtomicBool::new(false));

    app.transfers.insert(
        0,
        TransferItem {
            id: transfer_id,
            kind: TransferKind::Download,
            name: file_name.clone(),
            dest_path: Some(dest.clone()),
            transferred: transferred.clone(),
            total: total.clone(),
            status: TransferStatus::Running,
            cancel: cancel.clone(),
        },
    );
    app.transfer_shelf_open = true;
    ensure_transfer_poll_loop(app, cx);
    app.set_toast(format!("Downloading {file_name}…"), cx);

    let api = app.api.clone();
    let dest_for_task = dest.clone();
    cx.spawn(async move |this, cx| {
        let transferred_cb = transferred.clone();
        let total_cb = total.clone();
        let fname = file_name.clone();
        let res = gpui_tanstack::tokio_runtime()
            .spawn(async move {
                api.download_public_share_to_path(
                    &token,
                    nested_file_id,
                    &fname,
                    password.as_deref(),
                    &dest_for_task,
                    cancel,
                    move |done, tot| {
                        transferred_cb.store(done, Ordering::Relaxed);
                        if let Some(t) = tot {
                            total_cb.store(t, Ordering::Relaxed);
                        }
                    },
                )
                .await
            })
            .await;

        let _ = this.update(cx, |app, cx| {
            if let Some(item) = app.transfers.iter_mut().find(|t| t.id == transfer_id) {
                match res {
                    Ok(Ok(bytes)) => {
                        item.transferred.store(bytes, Ordering::Relaxed);
                        if item.total.load(Ordering::Relaxed) == 0 {
                            item.total.store(bytes, Ordering::Relaxed);
                        }
                        item.status = TransferStatus::Completed;
                        app.set_toast(
                            format!("Saved {} to {}", file_name, dest.display()),
                            cx,
                        );
                    }
                    Ok(Err(e)) if e.message == "Cancelled" => {
                        item.status = TransferStatus::Cancelled;
                        app.set_toast(format!("Cancelled download: {file_name}"), cx);
                    }
                    Ok(Err(e)) => {
                        item.status = TransferStatus::Failed(e.message.clone());
                        app.set_toast(format!("Download failed: {}", e.message), cx);
                    }
                    Err(e) => {
                        item.status = TransferStatus::Failed(e.to_string());
                        app.set_toast(format!("Download failed: {e}"), cx);
                    }
                }
            }
            cx.notify();
        });
    })
    .detach();
}

/// Enqueue one or more local files or folders for multipart upload into `parent_id`.
pub fn start_upload_paths(
    app: &mut TeldriveApp,
    paths: Vec<PathBuf>,
    parent_id: Option<Uuid>,
    cx: &mut Context<TeldriveApp>,
) {
    if paths.is_empty() {
        return;
    }
    let encrypt = app.pref_upload_encrypt;
    let conflict = conflict_policy_from_pref(app.pref_upload_conflict);
    let part_size_bytes = ((app.pref_upload_part_size_mib.clamp(1.0, 2048.0)) as u64) * 1024 * 1024;
    let concurrency = (app.pref_upload_concurrency.clamp(1.0, 12.0)) as usize;
    let api = app.api.clone();

    // Flatten immediate files vs directories.
    let mut direct_files: Vec<PathBuf> = Vec::new();
    let mut directories: Vec<PathBuf> = Vec::new();
    for p in paths {
        if p.is_dir() {
            directories.push(p);
        } else if p.is_file() {
            direct_files.push(p);
        }
    }

    for file_path in direct_files {
        spawn_single_file_upload(
            app,
            api.clone(),
            file_path,
            parent_id,
            encrypt,
            conflict,
            part_size_bytes,
            concurrency,
            cx,
        );
    }

    for dir_path in directories {
        let dir_name = dir_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Folder")
            .to_string();
        app.set_toast(format!("Uploading folder {dir_name}…"), cx);
        let api_dir = api.clone();
        cx.spawn(async move |this, cx| {
            // Walk directory on tokio pool, creating folders remotely and uploading files sequentially per folder.
            let files_to_upload = gpui_tanstack::tokio_runtime()
                .spawn(async move {
                    collect_folder_plan(&api_dir, &dir_path, parent_id).await
                })
                .await;
            let _ = this.update(cx, |app, cx| match files_to_upload {
                Ok(Ok(plan)) => {
                    if plan.is_empty() {
                        app.query_client.update(cx, |qc, cx| {
                            qc.invalidate_prefix(&["files"], cx);
                        });
                        app.set_toast(format!("Created empty folder {dir_name}"), cx);
                    } else {
                        for (path, folder_id) in plan {
                            spawn_single_file_upload(
                                app,
                                app.api.clone(),
                                path,
                                folder_id,
                                encrypt,
                                conflict,
                                part_size_bytes,
                                concurrency,
                                cx,
                            );
                        }
                    }
                }
                Ok(Err(err)) => app.set_toast(format!("Folder upload failed: {err}"), cx),
                Err(err) => app.set_toast(format!("Folder upload failed: {err}"), cx),
            });
        })
        .detach();
    }
}

async fn collect_folder_plan(
    api: &TeldriveApi,
    root_dir: &Path,
    parent_id: Option<Uuid>,
) -> Result<Vec<(PathBuf, Option<Uuid>)>, String> {
    let mut plan = Vec::new();
    let mut stack: Vec<(PathBuf, Option<Uuid>)> = vec![(root_dir.to_path_buf(), parent_id)];
    while let Some((dir, cur_parent)) = stack.pop() {
        let name = dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Folder")
            .to_string();
        let req = FolderCreateRequest {
            conflict_policy: NameConflictPolicy::Rename,
            mod_time: None,
            name: FolderCreateRequestName::from_str(&name).map_err(|e| e.to_string())?,
            parent_id: cur_parent,
        };
        let idem = Uuid::new_v4();
        let created = api
            .call_with_refresh(|client| {
                let req = req.clone();
                async move { client.create_folder(&idem, &req).await }
            })
            .await
            .map_err(|e| e.message)?;
        let folder_id = Some(created.id);
        let entries = std::fs::read_dir(&dir).map_err(|e| e.to_string())?;
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push((p, folder_id));
            } else if p.is_file() {
                plan.push((p, folder_id));
            }
        }
    }
    Ok(plan)
}

#[allow(clippy::too_many_arguments)]
fn spawn_single_file_upload(
    app: &mut TeldriveApp,
    api: TeldriveApi,
    file_path: PathBuf,
    parent_id: Option<Uuid>,
    encrypt: bool,
    conflict: NameConflictPolicy,
    preferred_part_size: u64,
    concurrency: usize,
    cx: &mut Context<TeldriveApp>,
) {
    let file_name = file_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file")
        .to_string();
    let meta = match std::fs::metadata(&file_path) {
        Ok(m) => m,
        Err(e) => {
            app.set_toast(format!("Cannot read {file_name}: {e}"), cx);
            return;
        }
    };
    let file_size = meta.len();
    let mod_time: DateTime<Utc> = meta
        .modified()
        .ok()
        .map(DateTime::<Utc>::from)
        .unwrap_or_else(Utc::now);

    let transfer_id = Uuid::new_v4();
    let transferred = Arc::new(AtomicU64::new(0));
    let total = Arc::new(AtomicU64::new(file_size));
    let cancel = Arc::new(AtomicBool::new(false));

    app.transfers.insert(
        0,
        TransferItem {
            id: transfer_id,
            kind: TransferKind::Upload,
            name: file_name.clone(),
            dest_path: Some(file_path.clone()),
            transferred: transferred.clone(),
            total: total.clone(),
            status: TransferStatus::Running,
            cancel: cancel.clone(),
        },
    );
    app.transfer_shelf_open = true;
    ensure_transfer_poll_loop(app, cx);

    cx.spawn(async move |this, cx| {
        let transferred_task = transferred.clone();
        let cancel_task = cancel.clone();
        let fname = file_name.clone();
        let res = gpui_tanstack::tokio_runtime()
            .spawn(async move {
                upload_file_multipart(
                    api,
                    file_path,
                    fname,
                    file_size,
                    mod_time,
                    parent_id,
                    encrypt,
                    conflict,
                    preferred_part_size,
                    concurrency,
                    transferred_task,
                    cancel_task,
                )
                .await
            })
            .await;

        let _ = this.update(cx, |app, cx| {
            if let Some(item) = app.transfers.iter_mut().find(|t| t.id == transfer_id) {
                match res {
                    Ok(Ok(())) => {
                        item.transferred.store(file_size, Ordering::Relaxed);
                        item.status = TransferStatus::Completed;
                        app.query_client.update(cx, |qc, cx| {
                            qc.invalidate_prefix(&["files"], cx);
                            qc.invalidate_prefix(<teldrive_api::ops::GetStorageStats as gpui_tanstack::OpenApiQuery<_>>::PREFIX, cx);
                        });
                        app.set_toast(format!("Uploaded {file_name}"), cx);
                    }
                    Ok(Err(msg)) if msg == "Cancelled" => {
                        item.status = TransferStatus::Cancelled;
                        app.set_toast(format!("Cancelled upload: {file_name}"), cx);
                    }
                    Ok(Err(msg)) => {
                        item.status = TransferStatus::Failed(msg.clone());
                        app.set_toast(format!("Upload failed: {msg}"), cx);
                    }
                    Err(e) => {
                        item.status = TransferStatus::Failed(e.to_string());
                        app.set_toast(format!("Upload failed: {e}"), cx);
                    }
                }
            }
            cx.notify();
        });
    })
    .detach();
}

#[allow(clippy::too_many_arguments)]
async fn upload_file_multipart(
    api: TeldriveApi,
    file_path: PathBuf,
    file_name: String,
    file_size: u64,
    mod_time: DateTime<Utc>,
    parent_id: Option<Uuid>,
    encryption: bool,
    conflict_policy: NameConflictPolicy,
    preferred_part_size: u64,
    concurrency: usize,
    transferred: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
) -> Result<(), String> {
    let req = UploadCreateRequest {
        conflict_policy,
        encryption,
        hash: None,
        mime_type: guess_mime_type(&file_path),
        mod_time,
        name: UploadCreateRequestName::from_str(&file_name).map_err(|e| e.to_string())?,
        parent_id,
        preferred_part_size: Some(preferred_part_size.max(1024 * 1024) as i64),
        size: file_size as i64,
    };
    let idem = Uuid::new_v4();
    let session = api
        .call_with_refresh(|client| {
            let req = req.clone();
            async move { client.create_upload(&idem, &req).await }
        })
        .await
        .map_err(|e| e.message)?;

    let upload_id = session.id;
    let part_size = (session.part_size.max(1024 * 1024)) as u64;
    let total_parts = if file_size == 0 {
        0
    } else {
        file_size.div_ceil(part_size) as i32
    };

    if total_parts > 0 {
        let sem = Arc::new(tokio::sync::Semaphore::new(concurrency.clamp(1, 12)));
        let mut handles = Vec::with_capacity(total_parts as usize);
        for part_no in 1..=total_parts {
            let offset = (part_no as u64 - 1) * part_size;
            let len = (file_size - offset).min(part_size) as usize;
            let api_c = api.clone();
            let path_c = file_path.clone();
            let sem_c = sem.clone();
            let transferred_c = transferred.clone();
            let cancel_c = cancel.clone();
            handles.push(tokio::spawn(async move {
                let _permit = sem_c
                    .acquire_owned()
                    .await
                    .map_err(|e| e.to_string())?;
                if cancel_c.load(Ordering::Relaxed) {
                    return Err("Cancelled".to_string());
                }
                let mut f = std::fs::File::open(&path_c).map_err(|e| e.to_string())?;
                f.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;
                let mut buf = vec![0u8; len];
                f.read_exact(&mut buf).map_err(|e| e.to_string())?;
                if cancel_c.load(Ordering::Relaxed) {
                    return Err("Cancelled".to_string());
                }
                api_c
                    .upload_part_bytes(upload_id, part_no, buf)
                    .await
                    .map_err(|e| e.message)?;
                transferred_c.fetch_add(len as u64, Ordering::Relaxed);
                Ok::<(), String>(())
            }));
        }

        for h in handles {
            match h.await {
                Ok(Ok(())) => {}
                Ok(Err(err)) => {
                    let _ = api
                        .call_with_refresh(|client| async move {
                            client.abort_upload(&upload_id).await
                        })
                        .await;
                    return Err(err);
                }
                Err(e) => {
                    let _ = api
                        .call_with_refresh(|client| async move {
                            client.abort_upload(&upload_id).await
                        })
                        .await;
                    return Err(e.to_string());
                }
            }
        }
    }

    if cancel.load(Ordering::Relaxed) {
        let _ = api
            .call_with_refresh(|client| async move { client.abort_upload(&upload_id).await })
            .await;
        return Err("Cancelled".to_string());
    }

    let complete_idem = Uuid::new_v4();
    api.call_with_refresh(|client| async move {
        client.complete_upload(&upload_id, &complete_idem).await
    })
    .await
    .map_err(|e| e.message)?;
    Ok(())
}

/// Keeps the UI repainting at ~5 Hz while any transfer is actively running.
pub fn ensure_transfer_poll_loop(app: &mut TeldriveApp, cx: &mut Context<TeldriveApp>) {
    if app.transfer_poll_active {
        return;
    }
    app.transfer_poll_active = true;
    cx.spawn(async move |this, cx| loop {
        cx.background_executor()
            .timer(std::time::Duration::from_millis(200))
            .await;
        let keep_going = this
            .update(cx, |app, cx| {
                let any_running = app
                    .transfers
                    .iter()
                    .any(|t| t.status == TransferStatus::Running);
                if any_running {
                    cx.notify();
                    true
                } else {
                    app.transfer_poll_active = false;
                    false
                }
            })
            .unwrap_or(false);
        if !keep_going {
            break;
        }
    })
    .detach();
}

/// Render the collapsible bottom-right Transfer Shelf whenever there are active/recent transfers.
pub fn render_transfer_shelf(
    app: &TeldriveApp,
    cx: &Context<TeldriveApp>,
) -> Option<AnyElement> {
    if app.transfers.is_empty() {
        return None;
    }
    let hero_theme = cx.hero_theme();
    let c = hero_theme.colors;
    let entity = cx.entity();
    let active_count = app
        .transfers
        .iter()
        .filter(|t| t.status == TransferStatus::Running)
        .count();
    let total_count = app.transfers.len();
    let header_title = if active_count > 0 {
        format!("Transfers ({active_count} active)")
    } else {
        format!("Transfers ({total_count} done)")
    };

    let mut card = Card::new()
        .border_1()
        .border_color(c.border)
        .bg(c.overlay)
        .shadow(hero_theme.shadows.overlay.clone())
        .w(px(340.0))
        .p(px(12.0))
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .text_size(px(13.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(c.foreground)
                        .child(icon_svg(icons::LAYERS, 14.0, c.accent))
                        .child(header_title),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            Button::new("transfers-toggle")
                                .label(if app.transfer_shelf_open { "Hide" } else { "Show" })
                                .variant(ButtonVariant::Ghost)
                                .with_size(HeroSize::Sm)
                                .on_click({
                                    let entity = entity.clone();
                                    move |_, _, cx| {
                                        entity.update(cx, |this, cx| {
                                            this.transfer_shelf_open = !this.transfer_shelf_open;
                                            cx.notify();
                                        });
                                    }
                                }),
                        )
                        .when(active_count == 0, |row| {
                            row.child(
                                Button::new("transfers-clear")
                                    .label("Clear")
                                    .variant(ButtonVariant::Ghost)
                                    .with_size(HeroSize::Sm)
                                    .on_click({
                                        let entity = entity.clone();
                                        move |_, _, cx| {
                                            entity.update(cx, |this, cx| {
                                                this.transfers.clear();
                                                cx.notify();
                                            });
                                        }
                                    }),
                            )
                        }),
                ),
        );

    if app.transfer_shelf_open {
        let mut list = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .max_h(px(260.0))
            .overflow_hidden();

        for (idx, item) in app.transfers.iter().take(8).enumerate() {
            let frac = item.progress_fraction();
            let done = item.transferred.load(Ordering::Relaxed);
            let tot = item.total.load(Ordering::Relaxed);
            let icon = match item.kind {
                TransferKind::Upload => icons::ARROW_UP_FROM_LINE,
                TransferKind::Download => icons::ARROW_DOWN_TO_LINE,
            };
            let status_text = match &item.status {
                TransferStatus::Running => {
                    if tot > 0 {
                        format!(
                            "{} / {} ({}%)",
                            format_bytes(done as i64),
                            format_bytes(tot as i64),
                            (frac * 100.0).round() as u32
                        )
                    } else {
                        format_bytes(done as i64)
                    }
                }
                TransferStatus::Completed => format!("Completed · {}", format_bytes(done as i64)),
                TransferStatus::Cancelled => "Cancelled".to_string(),
                TransferStatus::Failed(msg) => format!("Failed: {msg}"),
            };
            let bar_color = match &item.status {
                TransferStatus::Running => c.accent,
                TransferStatus::Completed => c.success,
                TransferStatus::Cancelled => c.muted,
                TransferStatus::Failed(_) => c.danger,
            };
            let cancel_flag = item.cancel.clone();
            let is_running = item.status == TransferStatus::Running;

            list = list.child(
                div()
                    .id(SharedString::from(format!("transfer-row-{idx}")))
                    .p(px(8.0))
                    .rounded(px(8.0))
                    .bg(theme::default_hover_tint(c.default))
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(icon_svg(icon, 13.0, bar_color))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(12.0))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(c.foreground)
                                            .truncate()
                                            .child(item.name.clone()),
                                    ),
                            )
                            .when(is_running, |row| {
                                row.child(
                                    Button::new(SharedString::from(format!(
                                        "transfer-cancel-{idx}"
                                    )))
                                    .label("Cancel")
                                    .variant(ButtonVariant::Ghost)
                                    .with_size(HeroSize::Sm)
                                    .on_click(move |_, _, _| {
                                        cancel_flag.store(true, Ordering::Relaxed);
                                    }),
                                )
                            }),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(4.0))
                            .rounded_full()
                            .bg(c.border)
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative(frac))
                                    .bg(bar_color),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(c.muted)
                            .truncate()
                            .child(status_text),
                    ),
            );
        }
        card = card.child(list);
    }

    Some(
        gpui::deferred(
            div()
                .absolute()
                .right(px(20.0))
                .bottom(px(20.0))
                .occlude()
                .child(card),
        )
        .with_priority(35)
        .into_any_element(),
    )
}
