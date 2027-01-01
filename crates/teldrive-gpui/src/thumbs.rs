//! Asynchronous image thumbnail fetcher + disk/memory cache for Grid & List views.
//!
//! Mirrors Teldrive Web's `grid-image.tsx` (`?w=<width>&q=80&v=<generation>`),
//! caching raw bytes under XDG cache (`prefs::thumbnail_cache_dir()`) and decoded
//! GPUI `RenderImage`s in memory with bounded concurrency.

use std::sync::{Arc, OnceLock};

use gpui::{Context, RenderImage};
use teldrive_api::types::{FileEntry, FileKind};
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::preview::image_viewer::dynamic_to_gpui_render_image;
use crate::{prefs, TeldriveApp};

#[derive(Clone)]
pub enum ThumbState {
    Loading,
    Ready(Arc<RenderImage>),
    Failed,
}

fn fetch_semaphore() -> &'static Arc<Semaphore> {
    static SEM: OnceLock<Arc<Semaphore>> = OnceLock::new();
    SEM.get_or_init(|| Arc::new(Semaphore::new(6)))
}

/// Returns true if `file` is an image that the Teldrive server can thumbnail.
pub fn is_thumbnail_candidate(file: &FileEntry) -> bool {
    if file.kind != FileKind::File {
        return false;
    }
    if let Some(mime) = file.mime_type.as_deref() {
        let m = mime.to_ascii_lowercase();
        if matches!(
            m.as_str(),
            "image/jpeg"
                | "image/jpg"
                | "image/png"
                | "image/webp"
                | "image/gif"
                | "image/bmp"
                | "image/heic"
                | "image/heif"
        ) {
            return true;
        }
    }
    let ext = file
        .name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "heic" | "heif"
    )
}

/// Look up a cached thumbnail or kick off an async fetch+decode if not yet loaded.
pub fn request_thumbnail(
    app: &TeldriveApp,
    file: &FileEntry,
    width: u32,
    cx: &Context<TeldriveApp>,
) -> Option<Arc<RenderImage>> {
    if !app.pref_thumbnails || app.demo_mode || !is_thumbnail_candidate(file) {
        return None;
    }
    let w = width.clamp(120, 640);
    let key = (file.id, file.generation, w);
    {
        let mut cache = app.thumb_cache.borrow_mut();
        if let Some(state) = cache.get(&key) {
            return match state {
                ThumbState::Ready(img) => Some(img.clone()),
                ThumbState::Loading | ThumbState::Failed => None,
            };
        }
        // Simple cap so memory stays bounded across large photo libraries.
        if cache.len() > 240 {
            cache.retain(|_, v| matches!(v, ThumbState::Loading));
        }
        cache.insert(key, ThumbState::Loading);
    }

    let api = app.api.clone();
    let file_id = file.id;
    let file_name = file.name.clone();
    let generation = file.generation;
    let sem = fetch_semaphore().clone();

    cx.spawn(async move |this, cx| {
        let decoded: Option<Arc<RenderImage>> = gpui_tanstack::tokio_runtime()
            .spawn(async move {
                let cache_dir = prefs::thumbnail_cache_dir();
                let disk_path = cache_dir.join(format!("{file_id}_{generation}_{w}.img"));
                let bytes = if let Ok(cached) = std::fs::read(&disk_path) {
                    if !cached.is_empty() {
                        Some(cached)
                    } else {
                        None
                    }
                } else {
                    None
                };

                let bytes = match bytes {
                    Some(b) => Some(b),
                    None => {
                        let _permit = sem.acquire_owned().await.ok()?;
                        match api
                            .fetch_thumbnail_bytes(file_id, &file_name, w, generation)
                            .await
                        {
                            Ok(Some(b)) if !b.is_empty() => {
                                let _ = std::fs::create_dir_all(&cache_dir);
                                let _ = std::fs::write(&disk_path, &b);
                                Some(b)
                            }
                            _ => None,
                        }
                    }
                }?;

                tokio::task::spawn_blocking(move || {
                    let dyn_img = image::load_from_memory(&bytes).ok()?;
                    Some(dynamic_to_gpui_render_image(&dyn_img))
                })
                .await
                .ok()
                .flatten()
            })
            .await
            .ok()
            .flatten();

        let _ = this.update(cx, |app, cx| {
            let mut cache = app.thumb_cache.borrow_mut();
            match decoded {
                Some(img) => {
                    cache.insert(key, ThumbState::Ready(img));
                }
                None => {
                    cache.insert(key, ThumbState::Failed);
                }
            }
            cx.notify();
        });
    })
    .detach();

    None
}

pub type ThumbKey = (Uuid, i64, u32);
