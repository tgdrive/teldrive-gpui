//! TanStack Query hooks, query keys, route prefetchers, and mutations wired
//! directly to the OpenAPI-generated `teldrive_api::Client`.

use std::num::NonZeroU32;
use std::str::FromStr;
use std::sync::Arc;

use chrono::{Duration as ChronoDuration, NaiveDate, Utc};
use gpui::{Context, Image, ImageFormat};
use gpui_tanstack::{QueryClient, QueryError, QueryKey, QueryOptions, QuerySnapshot};
use teldrive_api::{
    ApiError, TeldriveApi,
    types::{
        AdminUserSummary, ApiKeySummary, BookmarkFilesRequest, BotCreateRequest, BotSummary,
        ChannelCreateRequest, ChannelCreateRequestName, ChannelHealth, ChannelSummary,
        FileAccessGrantCreateRequest, FileAccessGrantSummary, FileBulkMoveRequest, FileBulkTrashRequest, FileCategory,
        FileCategoryStatistics, FileCopyRequest, FileEntry, FileKind, FileListScope, FileSort,
        FileStatus,
        FileUpdateRequest, FileUpdateRequestName, FolderCreateRequest, FolderCreateRequestName,
        Job, JobAttemptError, JobPage, JobPageMeta, JobQueue, JobQueueList, JobState,
        JobStatistics, ListApiKeysResponse, ListBotsResponse, ListChannelsResponse,
        ListFileSharesResponse, ListFilesPath, ListFilesResponse, ListFilesSearch,
        ListSessionsResponse, MoveConflictPolicy, NameConflictPolicy, PeriodicJob,
        PeriodicJobCatalog, PeriodicJobCreate, PeriodicJobList, PeriodicJobUpdate, PublicShare,
        SessionSummary, ShareCreateRequest, ShareCreateRequestPassword, SharePermission, SortOrder,
        SharedWithMeEntry, StorageActivity, StorageChannelStatistic, StorageCleanupStatistics,
        StorageDashboard, StorageGrowthPoint, StorageSummary, UserAdminUpdateRequest, UserProfile,
        UserRole, UserSearchResult,
    },
};
use uuid::Uuid;

use crate::router::{FilesSearch, SearchParams, SettingsTab, TaskSearch, TeldriveRoute};

pub fn api_err(e: ApiError) -> QueryError {
    QueryError {
        status: e.status,
        message: e.message,
        retryable: e.retryable,
        retry_after_seconds: e.retry_after_seconds,
    }
}

pub mod keys {
    use gpui_tanstack::QueryKey;
    use teldrive_api::types::JobState;
    use uuid::Uuid;

    pub fn me() -> QueryKey {
        QueryKey::new(["me"])
    }

    pub fn me_photo() -> QueryKey {
        QueryKey::new(["me", "photo"])
    }

    pub fn files(scope: &str) -> QueryKey {
        QueryKey::new(["files", scope])
    }

    pub fn trash() -> QueryKey {
        QueryKey::new(["files", "trash"])
    }

    pub fn search(query: &str) -> QueryKey {
        QueryKey::new(["files", "search", query])
    }

    pub fn shared() -> QueryKey {
        QueryKey::new(["shared"])
    }

    pub fn shared_with_me() -> QueryKey {
        QueryKey::new(["shared-with-me"])
    }

    pub fn storage_stats() -> QueryKey {
        QueryKey::new(["get", "/v1/storage/stats"])
    }

    pub fn jobs(status: JobState) -> QueryKey {
        QueryKey::new(["get", "/v1/jobs", &format!("{status:?}")])
    }

    pub fn job_detail(job_id: &str) -> QueryKey {
        QueryKey::new(["get", "/v1/jobs/{jobId}", job_id])
    }

    pub fn job_statistics() -> QueryKey {
        QueryKey::new(["get", "/v1/jobs/statistics"])
    }

    pub fn job_queues() -> QueryKey {
        QueryKey::new(["get", "/v1/jobs/queues"])
    }

    pub fn channels() -> QueryKey {
        QueryKey::new(["channels"])
    }

    pub fn bots() -> QueryKey {
        QueryKey::new(["bots"])
    }

    pub fn sessions() -> QueryKey {
        QueryKey::new(["sessions"])
    }

    pub fn api_keys() -> QueryKey {
        QueryKey::new(["api-keys"])
    }

    pub fn periodic_jobs() -> QueryKey {
        QueryKey::new(["periodic-jobs"])
    }

    pub fn periodic_job_catalog() -> QueryKey {
        QueryKey::new(["periodic-jobs", "catalog"])
    }

    pub fn admin_users() -> QueryKey {
        QueryKey::new(["admin-users"])
    }

    pub fn file_shares(file_id: Uuid) -> QueryKey {
        QueryKey::new(["file-shares", &file_id.to_string()])
    }

    #[allow(dead_code)]
    pub fn file_grants(file_id: Uuid) -> QueryKey {
        QueryKey::new(["file-grants", &file_id.to_string()])
    }

    pub fn shared_folder(parent_id: Uuid) -> QueryKey {
        QueryKey::new(["shared-folder", &parent_id.to_string()])
    }
}

pub fn ensure_me(
    qc: &mut QueryClient,
    api: TeldriveApi,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<UserProfile> {
    qc.ensure_query(
        keys::me(),
        QueryOptions::default().stale_secs(60).max_retries(1),
        move || {
            let api = api.clone();
            async move {
                api.call_with_refresh(|client| async move { client.get_current_user().await })
                    .await
                    .map_err(api_err)
            }
        },
        cx,
    )
}

fn detect_image_format(bytes: &[u8], content_type: Option<&str>) -> ImageFormat {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return ImageFormat::Png;
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return ImageFormat::Jpeg;
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return ImageFormat::Webp;
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return ImageFormat::Gif;
    }
    if let Some(ct) = content_type {
        let lower = ct.to_ascii_lowercase();
        if lower.contains("png") {
            return ImageFormat::Png;
        }
        if lower.contains("webp") {
            return ImageFormat::Webp;
        }
        if lower.contains("gif") {
            return ImageFormat::Gif;
        }
    }
    ImageFormat::Jpeg
}

pub fn ensure_me_photo(
    qc: &mut QueryClient,
    api: TeldriveApi,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<Option<Arc<Image>>> {
    qc.ensure_query(
        keys::me_photo(),
        QueryOptions::default().stale_secs(300).max_retries(0),
        move || {
            let api = api.clone();
            async move {
                match api.fetch_profile_photo().await {
                    Ok(Some((bytes, content_type))) => {
                        let format = detect_image_format(&bytes, content_type.as_deref());
                        Ok(Some(Arc::new(Image::from_bytes(format, bytes))))
                    }
                    Ok(None) => Ok(None),
                    Err(_) => Ok(None),
                }
            }
        },
        cx,
    )
}

pub fn ensure_files(
    qc: &mut QueryClient,
    api: TeldriveApi,
    search: &FilesSearch,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<ListFilesResponse> {
    let key = keys::files(&search.scope_key());
    let search = search.clone();
    qc.ensure_query(
        key,
        QueryOptions::default().stale_secs(15),
        move || {
            let api = api.clone();
            let s = search.clone();
            async move {
                let query_val = if s.query.trim().is_empty() {
                    None
                } else {
                    ListFilesSearch::from_str(s.query.trim()).ok()
                };
                let is_drive_scope = s.recent || s.bookmarked || query_val.is_some();
                let parent_id = if is_drive_scope { None } else { s.parent_id };
                let path_val = if is_drive_scope || parent_id.is_some() || s.path == "/" {
                    None
                } else {
                    ListFilesPath::from_str(&s.path).ok()
                };
                let scope = if is_drive_scope {
                    Some(FileListScope::Drive)
                } else {
                    Some(FileListScope::Folder)
                };
                let bookmarked = if s.bookmarked { Some(true) } else { None };
                let kind = if s.recent { Some(FileKind::File) } else { None };
                let updated_after = if s.recent {
                    Some(Utc::now() - ChronoDuration::days(30))
                } else {
                    None
                };
                api.call_with_refresh(|client| {
                    let parent_id = parent_id;
                    let path_val = path_val.clone();
                    let query_val = query_val.clone();
                    let updated_after = updated_after;
                    let order = s.order;
                    let sort = s.sort;
                    async move {
                        client
                            .list_files(
                                bookmarked,
                                None,
                                None,
                                None,
                                kind,
                                NonZeroU32::new(100),
                                Some(order),
                                parent_id.as_ref(),
                                path_val.as_ref(),
                                scope,
                                query_val.as_ref(),
                                None,
                                Some(sort),
                                Some(FileStatus::Active),
                                updated_after.as_ref(),
                                None,
                            )
                            .await
                    }
                })
                .await
                .map_err(api_err)
            }
        },
        cx,
    )
}

pub fn ensure_files_with_previous(
    qc: &mut QueryClient,
    api: TeldriveApi,
    search: &FilesSearch,
    previous_search: Option<&FilesSearch>,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<ListFilesResponse> {
    let key = keys::files(&search.scope_key());
    let prev_key = previous_search.map(|p| keys::files(&p.scope_key()));
    let _ = ensure_files(qc, api, search, cx);
    qc.get_snapshot_with_previous(
        &key,
        prev_key.as_ref(),
        std::time::Duration::from_secs(15),
    )
}

/// Append the next page of files using `next_cursor` and merge into the QueryClient cache.
pub async fn fetch_files_page(
    api: TeldriveApi,
    search: FilesSearch,
    cursor: String,
) -> Result<ListFilesResponse, QueryError> {
    let query_val = if search.query.trim().is_empty() {
        None
    } else {
        ListFilesSearch::from_str(search.query.trim()).ok()
    };
    let is_drive_scope = search.recent || search.bookmarked || query_val.is_some();
    let parent_id = if is_drive_scope { None } else { search.parent_id };
    let path_val = if is_drive_scope || parent_id.is_some() || search.path == "/" {
        None
    } else {
        ListFilesPath::from_str(&search.path).ok()
    };
    let scope = if is_drive_scope {
        Some(FileListScope::Drive)
    } else {
        Some(FileListScope::Folder)
    };
    let bookmarked = if search.bookmarked { Some(true) } else { None };
    let kind = if search.recent { Some(FileKind::File) } else { None };
    let updated_after = if search.recent {
        Some(Utc::now() - ChronoDuration::days(30))
    } else {
        None
    };
    let cursor_val = teldrive_api::types::Cursor::from_str(&cursor).ok();
    api.call_with_refresh(|client| {
        let parent_id = parent_id;
        let path_val = path_val.clone();
        let query_val = query_val.clone();
        let updated_after = updated_after;
        let cursor_val = cursor_val.clone();
        let order = search.order;
        let sort = search.sort;
        async move {
            client
                .list_files(
                    bookmarked,
                    None,
                    cursor_val.as_ref(),
                    None,
                    kind,
                    NonZeroU32::new(100),
                    Some(order),
                    parent_id.as_ref(),
                    path_val.as_ref(),
                    scope,
                    query_val.as_ref(),
                    None,
                    Some(sort),
                    Some(FileStatus::Active),
                    updated_after.as_ref(),
                    None,
                )
                .await
        }
    })
    .await
    .map_err(api_err)
}

/// Append the next page of trashed files using `next_cursor`.
pub async fn fetch_trash_page(
    api: TeldriveApi,
    cursor: String,
) -> Result<ListFilesResponse, QueryError> {
    let cursor_val = teldrive_api::types::Cursor::from_str(&cursor).ok();
    api.call_with_refresh(|client| {
        let cursor_val = cursor_val.clone();
        async move {
            client
                .list_files(
                    None,
                    None,
                    cursor_val.as_ref(),
                    None,
                    None,
                    NonZeroU32::new(100),
                    Some(SortOrder::Desc),
                    None,
                    None,
                    None,
                    None,
                    None,
                    Some(FileSort::UpdatedAt),
                    Some(FileStatus::Trashed),
                    None,
                    None,
                )
                .await
        }
    })
    .await
    .map_err(api_err)
}

/// Append the next page of search results using `next_cursor`.
pub async fn fetch_search_page(
    api: TeldriveApi,
    params: SearchParams,
    cursor: String,
) -> Result<ListFilesResponse, QueryError> {
    let q = params.query.trim();
    let search_val = if q.is_empty() {
        None
    } else {
        ListFilesSearch::from_str(q).ok()
    };
    let categories = params.category.map(|c| vec![c]);
    let cursor_val = teldrive_api::types::Cursor::from_str(&cursor).ok();
    api.call_with_refresh(|client| {
        let categories = categories.clone();
        let search_val = search_val.clone();
        let cursor_val = cursor_val.clone();
        let encrypted = params.encrypted;
        let kind = params.kind;
        let order = params.order;
        let sort = params.sort;
        async move {
            client
                .list_files(
                    None,
                    categories.as_ref(),
                    cursor_val.as_ref(),
                    encrypted,
                    kind,
                    NonZeroU32::new(100),
                    Some(order),
                    None,
                    None,
                    Some(FileListScope::Drive),
                    search_val.as_ref(),
                    None,
                    Some(sort),
                    Some(FileStatus::Active),
                    None,
                    None,
                )
                .await
        }
    })
    .await
    .map_err(api_err)
}

/// Merge a newly fetched `ListFilesResponse` page into an existing cached `QueryClient` entry.
pub fn merge_files_page(
    qc: &mut QueryClient,
    key: QueryKey,
    next_page: ListFilesResponse,
    cx: &mut Context<QueryClient>,
) {
    let snap = qc.get_snapshot::<ListFilesResponse>(&key, std::time::Duration::from_secs(3600));
    let mut merged = snap
        .data
        .map(|a| (*a).clone())
        .unwrap_or(ListFilesResponse {
            items: Vec::new(),
            next_cursor: None,
        });
    let mut seen: std::collections::HashSet<Uuid> = merged.items.iter().map(|f| f.id).collect();
    for item in next_page.items {
        if seen.insert(item.id) {
            merged.items.push(item);
        }
    }
    merged.next_cursor = next_page.next_cursor;
    qc.set_query_data(key, merged, cx);
}

pub fn ensure_trash(
    qc: &mut QueryClient,
    api: TeldriveApi,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<ListFilesResponse> {
    qc.ensure_query(
        keys::trash(),
        QueryOptions::default().stale_secs(15),
        move || {
            let api = api.clone();
            async move {
                api.call_with_refresh(|client| async move {
                    client
                        .list_files(
                            None,
                            None,
                            None,
                            None,
                            None,
                            NonZeroU32::new(100),
                            Some(SortOrder::Desc),
                            None,
                            None,
                            None,
                            None,
                            None,
                            Some(FileSort::UpdatedAt),
                            Some(FileStatus::Trashed),
                            None,
                            None,
                        )
                        .await
                })
                .await
                .map_err(api_err)
            }
        },
        cx,
    )
}

pub fn ensure_search(
    qc: &mut QueryClient,
    api: TeldriveApi,
    params: &SearchParams,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<ListFilesResponse> {
    let key = keys::search(&params.scope_key());
    let params = params.clone();
    qc.ensure_query(
        key,
        QueryOptions::default().stale_secs(15),
        move || {
            let api = api.clone();
            let p = params.clone();
            async move {
                let q = p.query.trim();
                let search_val = if q.is_empty() {
                    None
                } else {
                    ListFilesSearch::from_str(q).ok()
                };
                let categories = p.category.map(|c| vec![c]);
                api.call_with_refresh(|client| {
                    let categories = categories.clone();
                    let search_val = search_val.clone();
                    async move {
                        client
                            .list_files(
                                None,
                                categories.as_ref(),
                                None,
                                p.encrypted,
                                p.kind,
                                NonZeroU32::new(100),
                                Some(p.order),
                                None,
                                None,
                                Some(FileListScope::Drive),
                                search_val.as_ref(),
                                None,
                                Some(p.sort),
                                Some(FileStatus::Active),
                                None,
                                None,
                            )
                            .await
                    }
                })
                .await
                .map_err(api_err)
            }
        },
        cx,
    )
}

pub fn ensure_shared_folder(
    qc: &mut QueryClient,
    api: TeldriveApi,
    parent_id: Uuid,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<ListFilesResponse> {
    qc.ensure_query(
        keys::shared_folder(parent_id),
        QueryOptions::default().stale_secs(15),
        move || {
            let api = api.clone();
            async move {
                api.call_with_refresh(|client| async move {
                    client
                        .list_files(
                            None,
                            None,
                            None,
                            None,
                            None,
                            NonZeroU32::new(100),
                            None,
                            Some(&parent_id),
                            None,
                            Some(FileListScope::Folder),
                            None,
                            None,
                            None,
                            Some(FileStatus::Active),
                            None,
                            None,
                        )
                        .await
                })
                .await
                .map_err(api_err)
            }
        },
        cx,
    )
}

pub fn ensure_admin_users(
    qc: &mut QueryClient,
    api: TeldriveApi,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<Vec<AdminUserSummary>> {
    qc.ensure_query(
        keys::admin_users(),
        QueryOptions::default().stale_secs(30),
        move || {
            let api = api.clone();
            async move {
                api.call_with_refresh(|client| async move {
                    client.list_admin_users(None).await
                })
                .await
                .map_err(api_err)
            }
        },
        cx,
    )
}

pub fn ensure_file_shares(
    qc: &mut QueryClient,
    api: TeldriveApi,
    file_id: Uuid,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<ListFileSharesResponse> {
    qc.ensure_query(
        keys::file_shares(file_id),
        QueryOptions::default().stale_secs(15),
        move || {
            let api = api.clone();
            async move {
                api.call_with_refresh(|client| async move {
                    client.list_file_shares(&file_id, None, NonZeroU32::new(50)).await
                })
                .await
                .map_err(api_err)
            }
        },
        cx,
    )
}

#[allow(dead_code)]
pub fn ensure_file_grants(
    qc: &mut QueryClient,
    api: TeldriveApi,
    file_id: Uuid,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<Vec<FileAccessGrantSummary>> {
    qc.ensure_query(
        keys::file_grants(file_id),
        QueryOptions::default().stale_secs(15),
        move || {
            let api = api.clone();
            async move {
                api.call_with_refresh(|client| async move {
                    client.list_file_access_grants(&file_id).await
                })
                .await
                .map_err(api_err)
            }
        },
        cx,
    )
}

pub fn ensure_shared(
    qc: &mut QueryClient,
    api: TeldriveApi,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<Vec<FileEntry>> {
    qc.ensure_query(
        keys::shared(),
        QueryOptions::default(),
        move || {
            let api = api.clone();
            async move {
                api.call_with_refresh(|client| async move { client.list_shared().await })
                    .await
                    .map_err(api_err)
            }
        },
        cx,
    )
}

pub fn ensure_shared_with_me(
    qc: &mut QueryClient,
    api: TeldriveApi,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<Vec<SharedWithMeEntry>> {
    qc.ensure_query(
        keys::shared_with_me(),
        QueryOptions::default(),
        move || {
            let api = api.clone();
            async move {
                api.call_with_refresh(|client| async move { client.list_shared_with_me().await })
                    .await
                    .map_err(api_err)
            }
        },
        cx,
    )
}

pub fn ensure_storage_stats(
    qc: &mut QueryClient,
    api: TeldriveApi,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<StorageDashboard> {
    qc.ensure_query(
        keys::storage_stats(),
        QueryOptions::default().stale_secs(30),
        move || {
            let api = api.clone();
            async move {
                api.call_with_refresh(|client| async move { client.get_storage_stats().await })
                    .await
                    .map_err(api_err)
            }
        },
        cx,
    )
}

pub fn ensure_jobs(
    qc: &mut QueryClient,
    api: TeldriveApi,
    status: JobState,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<JobPage> {
    qc.ensure_query(
        keys::jobs(status),
        QueryOptions::default().stale_secs(5),
        move || {
            let api = api.clone();
            async move {
                api.call_with_refresh(|client| async move {
                    client
                        .list_jobs(None, NonZeroU32::new(50), None, Some(status), None)
                        .await
                })
                .await
                .map_err(api_err)
            }
        },
        cx,
    )
}

pub fn ensure_job_stats(
    qc: &mut QueryClient,
    api: TeldriveApi,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<JobStatistics> {
    qc.ensure_query(
        keys::job_statistics(),
        QueryOptions::default().stale_secs(5),
        move || {
            let api = api.clone();
            async move {
                api.call_with_refresh(|client| async move { client.get_job_statistics().await })
                    .await
                    .map_err(api_err)
            }
        },
        cx,
    )
}

pub fn ensure_job_queues(
    qc: &mut QueryClient,
    api: TeldriveApi,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<JobQueueList> {
    qc.ensure_query(
        keys::job_queues(),
        QueryOptions::default().stale_secs(10),
        move || {
            let api = api.clone();
            async move {
                api.call_with_refresh(|client| async move { client.list_job_queues().await })
                    .await
                    .map_err(api_err)
            }
        },
        cx,
    )
}

pub fn ensure_job_detail(
    qc: &mut QueryClient,
    api: TeldriveApi,
    job_id: &str,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<Job> {
    let key = keys::job_detail(job_id);
    let id = job_id.to_string();
    qc.ensure_query(
        key,
        QueryOptions::default().stale_secs(5),
        move || {
            let api = api.clone();
            let id = id.clone();
            async move {
                api.call_with_refresh(|client| {
                    let id = id.clone();
                    async move { client.get_job(&id).await }
                })
                .await
                .map_err(api_err)
            }
        },
        cx,
    )
}

pub fn ensure_channels(
    qc: &mut QueryClient,
    api: TeldriveApi,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<ListChannelsResponse> {
    qc.ensure_query(
        keys::channels(),
        QueryOptions::default(),
        move || {
            let api = api.clone();
            async move {
                api.call_with_refresh(|client| async move {
                    client.list_channels(None, NonZeroU32::new(50)).await
                })
                .await
                .map_err(api_err)
            }
        },
        cx,
    )
}

pub fn ensure_bots(
    qc: &mut QueryClient,
    api: TeldriveApi,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<ListBotsResponse> {
    qc.ensure_query(
        keys::bots(),
        QueryOptions::default(),
        move || {
            let api = api.clone();
            async move {
                api.call_with_refresh(|client| async move {
                    client.list_bots(None, NonZeroU32::new(50)).await
                })
                .await
                .map_err(api_err)
            }
        },
        cx,
    )
}

pub fn ensure_sessions(
    qc: &mut QueryClient,
    api: TeldriveApi,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<ListSessionsResponse> {
    qc.ensure_query(
        keys::sessions(),
        QueryOptions::default(),
        move || {
            let api = api.clone();
            async move {
                api.call_with_refresh(|client| async move {
                    client.list_sessions(None, NonZeroU32::new(50)).await
                })
                .await
                .map_err(api_err)
            }
        },
        cx,
    )
}

pub fn ensure_api_keys(
    qc: &mut QueryClient,
    api: TeldriveApi,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<ListApiKeysResponse> {
    qc.ensure_query(
        keys::api_keys(),
        QueryOptions::default(),
        move || {
            let api = api.clone();
            async move {
                api.call_with_refresh(|client| async move {
                    client.list_api_keys(None, NonZeroU32::new(50)).await
                })
                .await
                .map_err(api_err)
            }
        },
        cx,
    )
}

pub fn ensure_periodic_jobs(
    qc: &mut QueryClient,
    api: TeldriveApi,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<PeriodicJobList> {
    qc.ensure_query(
        keys::periodic_jobs(),
        QueryOptions::default(),
        move || {
            let api = api.clone();
            async move {
                api.call_with_refresh(|client| async move { client.list_periodic_jobs().await })
                    .await
                    .map_err(api_err)
            }
        },
        cx,
    )
}

pub fn ensure_periodic_job_catalog(
    qc: &mut QueryClient,
    api: TeldriveApi,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<PeriodicJobCatalog> {
    qc.ensure_query(
        keys::periodic_job_catalog(),
        QueryOptions::default(),
        move || {
            let api = api.clone();
            async move {
                api.call_with_refresh(|client| async move {
                    client.get_periodic_job_catalog().await
                })
                .await
                .map_err(api_err)
            }
        },
        cx,
    )
}

/// TanStack Router `preload="intent"` + route loader dispatcher.
pub fn preload_route(
    route: &TeldriveRoute,
    qc: &mut QueryClient,
    api: TeldriveApi,
    cx: &mut Context<QueryClient>,
) {
    match route {
        TeldriveRoute::Login => {}
        TeldriveRoute::Files(search) => {
            let _ = ensure_files(qc, api, search, cx);
        }
        TeldriveRoute::Search(s) => {
            let _ = ensure_search(qc, api, s, cx);
        }
        TeldriveRoute::Shared(s) => {
            if let Some(pid) = s.parent_id {
                let _ = ensure_shared_folder(qc, api, pid, cx);
            } else {
                let _ = ensure_shared(qc, api, cx);
            }
        }
        TeldriveRoute::SharedWithMe(s) => {
            if let Some(pid) = s.parent_id {
                let _ = ensure_shared_folder(qc, api, pid, cx);
            } else {
                let _ = ensure_shared_with_me(qc, api, cx);
            }
        }
        TeldriveRoute::Trash => {
            let _ = ensure_trash(qc, api, cx);
        }
        TeldriveRoute::Storage => {
            let _ = ensure_storage_stats(qc, api, cx);
        }
        TeldriveRoute::Tasks(TaskSearch { status, .. }) => {
            let _ = ensure_jobs(qc, api.clone(), *status, cx);
            let _ = ensure_job_stats(qc, api.clone(), cx);
            let _ = ensure_job_queues(qc, api, cx);
        }
        TeldriveRoute::TaskDetail { job_id } => {
            let _ = ensure_job_detail(qc, api.clone(), job_id, cx);
            let _ = ensure_job_stats(qc, api, cx);
        }
        TeldriveRoute::Settings(tab) => match tab {
            SettingsTab::Channels => {
                let _ = ensure_channels(qc, api, cx);
            }
            SettingsTab::Bots => {
                let _ = ensure_bots(qc, api, cx);
            }
            SettingsTab::Sessions => {
                let _ = ensure_sessions(qc, api, cx);
            }
            SettingsTab::ApiKeys => {
                let _ = ensure_api_keys(qc, api, cx);
            }
            SettingsTab::PeriodicJobs => {
                let _ = ensure_periodic_jobs(qc, api.clone(), cx);
                let _ = ensure_periodic_job_catalog(qc, api, cx);
            }
            SettingsTab::Users => {
                let _ = ensure_admin_users(qc, api, cx);
            }
            _ => {
                let _ = ensure_me(qc, api, cx);
            }
        },
    }
}

/// Mutation: create folder via generated `create_folder` + invalidate `["files"]`.
pub fn mutate_create_folder(
    qc: &mut QueryClient,
    api: TeldriveApi,
    name: String,
    parent_id: Option<Uuid>,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "create_folder",
        async move {
            let req = FolderCreateRequest {
                conflict_policy: NameConflictPolicy::Fail,
                mod_time: None,
                name: FolderCreateRequestName::from_str(&name)
                    .map_err(|e| QueryError::new(e.to_string()))?,
                parent_id,
            };
            let key = Uuid::new_v4();
            api.call_with_refresh(|client| {
                let req = req.clone();
                async move { client.create_folder(&key, &req).await }
            })
            .await
            .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["files"], cx);
            }
        },
        cx,
    );
}

/// Mutation: move a file to trash via generated `trash_file` + invalidate `["files"]`.
#[allow(dead_code)]
pub fn mutate_trash_file(
    qc: &mut QueryClient,
    api: TeldriveApi,
    file_id: Uuid,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "trash_file",
        async move {
            api.call_with_refresh(|client| async move { client.trash_file(&file_id).await })
                .await
                .map(|_| ())
                .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["files"], cx);
            }
        },
        cx,
    );
}

/// Mutation: restore a trashed file via generated `restore_file`.
pub fn mutate_restore_file(
    qc: &mut QueryClient,
    api: TeldriveApi,
    file_id: Uuid,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "restore_file",
        async move {
            let idem = Uuid::new_v4();
            api.call_with_refresh(|client| async move {
                client.restore_file(&file_id, &idem).await
            })
            .await
            .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["files"], cx);
            }
        },
        cx,
    );
}

/// Mutation: bookmark or unbookmark file via generated `bookmark_files` / `remove_file_bookmarks`.
#[allow(dead_code)]
pub fn mutate_bookmark(
    qc: &mut QueryClient,
    api: TeldriveApi,
    file_id: Uuid,
    add: bool,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "bookmark_file",
        async move {
            let body = BookmarkFilesRequest {
                file_ids: vec![file_id],
            };
            let res = if add {
                api.call_with_refresh(|client| {
                    let body = body.clone();
                    async move { client.bookmark_files(&body).await }
                })
                .await
            } else {
                api.call_with_refresh(|client| {
                    let body = body.clone();
                    async move { client.remove_file_bookmarks(&body).await }
                })
                .await
            };
            res.map(|_| ()).map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["files"], cx);
            }
        },
        cx,
    );
}

/// Mutation: empty trash via generated `clean_trash`.
pub fn mutate_clean_trash(
    qc: &mut QueryClient,
    api: TeldriveApi,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "clean_trash",
        async move {
            api.call_with_refresh(|client| async move { client.clean_trash().await })
                .await
                .map(|_| ())
                .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["files"], cx);
            }
        },
        cx,
    );
}

/// Mutation: retry a failed/cancelled/discarded job.
pub fn mutate_retry_job(
    qc: &mut QueryClient,
    api: TeldriveApi,
    job_id: String,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "retry_job",
        async move {
            api.call_with_refresh(|client| {
                let job_id = job_id.clone();
                async move { client.retry_job(&job_id).await }
            })
            .await
            .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["get", "/v1/jobs"], cx);
            }
        },
        cx,
    );
}

/// Mutation: cancel an active job.
pub fn mutate_cancel_job(
    qc: &mut QueryClient,
    api: TeldriveApi,
    job_id: String,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "cancel_job",
        async move {
            api.call_with_refresh(|client| {
                let job_id = job_id.clone();
                async move { client.cancel_job(&job_id).await }
            })
            .await
            .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["get", "/v1/jobs"], cx);
            }
        },
        cx,
    );
}

/// Mutation: delete a single job.
pub fn mutate_delete_job(
    qc: &mut QueryClient,
    api: TeldriveApi,
    job_id: String,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "delete_job",
        async move {
            api.call_with_refresh(|client| {
                let job_id = job_id.clone();
                async move { client.delete_job(&job_id).await }
            })
            .await
            .map(|_| ())
            .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["get", "/v1/jobs"], cx);
            }
        },
        cx,
    );
}

/// Mutation: purge all jobs in a cleanable state (completed/retryable/discarded).
pub fn mutate_purge_jobs(
    qc: &mut QueryClient,
    api: TeldriveApi,
    status: JobState,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "purge_jobs",
        async move {
            api.call_with_refresh(|client| async move { client.purge_jobs(status).await })
                .await
                .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["get", "/v1/jobs"], cx);
            }
        },
        cx,
    );
}

/// Mutation: pause or resume a job queue.
pub fn mutate_toggle_queue_pause(
    qc: &mut QueryClient,
    api: TeldriveApi,
    queue_name: String,
    pause: bool,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "toggle_queue_pause",
        async move {
            let res = if pause {
                api.call_with_refresh(|client| {
                    let queue_name = queue_name.clone();
                    async move { client.pause_job_queue(&queue_name).await }
                })
                .await
            } else {
                api.call_with_refresh(|client| {
                    let queue_name = queue_name.clone();
                    async move { client.resume_job_queue(&queue_name).await }
                })
                .await
            };
            res.map(|_| ()).map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["get", "/v1/jobs/queues"], cx);
            }
        },
        cx,
    );
}

/// Mutation: rename a file or folder via `update_file`.
pub fn mutate_rename_file(
    qc: &mut QueryClient,
    api: TeldriveApi,
    file_id: Uuid,
    new_name: String,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "rename_file",
        async move {
            let parsed = FileUpdateRequestName::from_str(&new_name)
                .map_err(|e| QueryError::new(e.to_string()))?;
            let body = FileUpdateRequest {
                name: Some(parsed),
                mod_time: None,
            };
            api.call_with_refresh(|client| {
                let body = body.clone();
                async move { client.update_file(&file_id, None, &body).await }
            })
            .await
            .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["files"], cx);
                qc.invalidate_prefix(&["shared"], cx);
            }
        },
        cx,
    );
}

/// Mutation: bulk move files to trash via `bulk_trash_files`.
pub fn mutate_bulk_trash_files(
    qc: &mut QueryClient,
    api: TeldriveApi,
    file_ids: Vec<Uuid>,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "bulk_trash_files",
        async move {
            let idem = Uuid::new_v4();
            let body = FileBulkTrashRequest { file_ids };
            api.call_with_refresh(|client| {
                let body = body.clone();
                async move { client.bulk_trash_files(&idem, &body).await }
            })
            .await
            .map(|_| ())
            .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["files"], cx);
                qc.invalidate_prefix(&["shared"], cx);
            }
        },
        cx,
    );
}

/// Mutation: permanently delete a single trashed item via `purge_file`.
pub fn mutate_purge_file(
    qc: &mut QueryClient,
    api: TeldriveApi,
    file_id: Uuid,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "purge_file",
        async move {
            api.call_with_refresh(|client| async move { client.purge_file(&file_id).await })
                .await
                .map(|_| ())
                .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["files"], cx);
            }
        },
        cx,
    );
}

/// Mutation: bulk bookmark or unbookmark multiple files.
pub fn mutate_bookmark_many(
    qc: &mut QueryClient,
    api: TeldriveApi,
    file_ids: Vec<Uuid>,
    add: bool,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "bookmark_many",
        async move {
            let body = BookmarkFilesRequest { file_ids };
            let res = if add {
                api.call_with_refresh(|client| {
                    let body = body.clone();
                    async move { client.bookmark_files(&body).await }
                })
                .await
            } else {
                api.call_with_refresh(|client| {
                    let body = body.clone();
                    async move { client.remove_file_bookmarks(&body).await }
                })
                .await
            };
            res.map(|_| ()).map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["files"], cx);
            }
        },
        cx,
    );
}

/// Mutation: bulk move files into a destination folder (`parent_id = None` for root).
pub fn mutate_bulk_move_files(
    qc: &mut QueryClient,
    api: TeldriveApi,
    file_ids: Vec<Uuid>,
    parent_id: Option<Uuid>,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "bulk_move_files",
        async move {
            let idem = Uuid::new_v4();
            let body = FileBulkMoveRequest {
                conflict_policy: MoveConflictPolicy::Rename,
                file_ids,
                parent_id,
            };
            api.call_with_refresh(|client| {
                let body = body.clone();
                async move { client.bulk_move_files(&idem, &body).await }
            })
            .await
            .map(|_| ())
            .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["files"], cx);
            }
        },
        cx,
    );
}

/// Mutation: copy files into a destination folder.
pub fn mutate_copy_files(
    qc: &mut QueryClient,
    api: TeldriveApi,
    file_ids: Vec<Uuid>,
    parent_id: Option<Uuid>,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "copy_files",
        async move {
            for fid in file_ids {
                let idem = Uuid::new_v4();
                let body = FileCopyRequest {
                    conflict_policy: NameConflictPolicy::Rename,
                    name: None,
                    parent_id,
                };
                api.call_with_refresh(|client| {
                    let body = body.clone();
                    async move { client.copy_file(&fid, &idem, &body).await }
                })
                .await
                .map_err(api_err)?;
            }
            Ok(())
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["files"], cx);
            }
        },
        cx,
    );
}

/// Mutation: revoke a public share link.
pub fn mutate_revoke_share(
    qc: &mut QueryClient,
    api: TeldriveApi,
    share_id: Uuid,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "revoke_share",
        async move {
            api.call_with_refresh(|client| async move { client.revoke_share(&share_id).await })
                .await
                .map(|_| ())
                .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["file-shares"], cx);
                qc.invalidate_prefix(&["shared"], cx);
            }
        },
        cx,
    );
}

/// Query: folders inside a given parent for the Move/Copy Folder Picker modal.
pub fn ensure_folder_picker_children(
    qc: &mut QueryClient,
    api: TeldriveApi,
    parent_id: Option<Uuid>,
    cx: &mut Context<QueryClient>,
) -> QuerySnapshot<ListFilesResponse> {
    let scope = parent_id
        .map(|u| u.to_string())
        .unwrap_or_else(|| "root".to_string());
    qc.ensure_query(
        QueryKey::new(["folder-picker", scope.as_str()]),
        QueryOptions::default().stale_secs(15),
        move || {
            let api = api.clone();
            async move {
                api.call_with_refresh(|client| async move {
                    let limit = NonZeroU32::new(200);
                    let path_param = if parent_id.is_none() {
                        ListFilesPath::from_str("/").ok()
                    } else {
                        None
                    };
                    client
                        .list_files(
                            None,
                            None,
                            None,
                            None,
                            Some(FileKind::Folder),
                            limit,
                            Some(SortOrder::Asc),
                            parent_id.as_ref(),
                            path_param.as_ref(),
                            None,
                            None,
                            None,
                            Some(FileSort::Name),
                            Some(FileStatus::Active),
                            None,
                            None,
                        )
                        .await
                })
                .await
                .map_err(api_err)
            }
        },
        cx,
    )
}

/// Mutation: grant a Telegram user access to a file or folder.
pub fn mutate_create_file_grant(
    qc: &mut QueryClient,
    api: TeldriveApi,
    file_id: Uuid,
    grantee_user_id: i64,
    permission: SharePermission,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "create_file_grant",
        async move {
            let body = FileAccessGrantCreateRequest {
                expires_at: None,
                grantee_user_id,
                permission,
            };
            api.call_with_refresh(|client| {
                let body = body.clone();
                async move { client.create_file_access_grant(&file_id, &body).await }
            })
            .await
            .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["file-grants"], cx);
                qc.invalidate_prefix(&["shared"], cx);
            }
        },
        cx,
    );
}

/// Mutation: revoke a user access grant.
pub fn mutate_revoke_file_grant(
    qc: &mut QueryClient,
    api: TeldriveApi,
    grant_id: Uuid,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "revoke_file_grant",
        async move {
            api.call_with_refresh(|client| async move {
                client.revoke_file_access_grant(&grant_id).await
            })
            .await
            .map(|_| ())
            .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["file-grants"], cx);
                qc.invalidate_prefix(&["shared"], cx);
            }
        },
        cx,
    );
}

/// Direct async lookup for a public share link token (with optional password header).
pub async fn fetch_public_share(
    api: TeldriveApi,
    token: String,
    password: Option<String>,
) -> Result<PublicShare, ApiError> {
    api.client()
        .get_public_share(&token, password.as_deref())
        .await
        .map(|r| r.into_inner())
        .map_err(ApiError::from_progenitor)
}

/// Direct async helper to create a public share link and return the one-time `ShareCreated`
/// payload (containing the opaque `token` and `public_url`).
pub async fn create_share_direct(
    api: TeldriveApi,
    file_id: Uuid,
    permission: SharePermission,
    password: Option<String>,
    expiry_days: Option<u32>,
) -> Result<teldrive_api::types::ShareCreated, ApiError> {
    let idem = Uuid::new_v4();
    let pw = match password {
        Some(p) if !p.trim().is_empty() => Some(
            ShareCreateRequestPassword::from_str(p.trim()).map_err(|e| ApiError {
                status: Some(422),
                message: e.to_string(),
                retry_after_seconds: None,
                retryable: false,
            })?,
        ),
        _ => None,
    };
    let expires_at = expiry_days.map(|d| Utc::now() + ChronoDuration::days(d as i64));
    let body = ShareCreateRequest {
        expires_at,
        max_downloads: None,
        password: pw,
        permission,
    };
    api.call_with_refresh(|client| {
        let body = body.clone();
        async move { client.create_share(&file_id, &idem, &body).await }
    })
    .await
}

/// Direct async server-side background upload import (`POST /v1/uploads/imports`).
pub async fn create_upload_import_direct(
    api: TeldriveApi,
    body: teldrive_api::types::UploadImportRequest,
) -> Result<teldrive_api::types::Job, ApiError> {
    api.call_with_refresh(|client| {
        let body = body.clone();
        async move { client.create_upload_import(&body).await }
    })
    .await
}

/// Direct async user search for resolving `@username` to Telegram `user_id` when granting access.
pub async fn search_users_direct(
    api: TeldriveApi,
    query: String,
) -> Result<Vec<UserSearchResult>, ApiError> {
    let q = teldrive_api::types::SearchUsersSearch::from_str(&query)
        .map_err(|_| ApiError {
            status: Some(422),
            message: "Search query must be 1–128 characters".to_string(),
            retry_after_seconds: None,
            retryable: false,
        })?;
    api.call_with_refresh(|client| {
        let q = q.clone();
        async move { client.search_users(&q).await }
    })
    .await
}

/// Mutation: update admin user role or disabled state.
pub fn mutate_update_admin_user(
    qc: &mut QueryClient,
    api: TeldriveApi,
    user_id: i64,
    role: Option<UserRole>,
    disabled: Option<bool>,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "update_admin_user",
        async move {
            let body = UserAdminUpdateRequest { disabled, role };
            api.call_with_refresh(|client| {
                let body = body.clone();
                async move { client.update_admin_user(user_id, &body).await }
            })
            .await
            .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["admin-users"], cx);
            }
        },
        cx,
    );
}

/// Mutation: create a storage channel.
pub fn mutate_create_channel(
    qc: &mut QueryClient,
    api: TeldriveApi,
    name: Option<String>,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "create_channel",
        async move {
            let idem = Uuid::new_v4();
            let parsed_name = match name {
                Some(n) if !n.trim().is_empty() => Some(
                    ChannelCreateRequestName::from_str(n.trim())
                        .map_err(|e| QueryError::new(e.to_string()))?,
                ),
                _ => None,
            };
            let body = ChannelCreateRequest {
                name: parsed_name,
                selected: true,
            };
            api.call_with_refresh(|client| {
                let body = body.clone();
                async move { client.create_channel(&idem, &body).await }
            })
            .await
            .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["channels"], cx);
            }
        },
        cx,
    );
}

/// Mutation: select active storage channel.
pub fn mutate_select_channel(
    qc: &mut QueryClient,
    api: TeldriveApi,
    channel_id: i64,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "select_channel",
        async move {
            api.call_with_refresh(|client| async move { client.select_channel(channel_id).await })
                .await
                .map(|_| ())
                .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["channels"], cx);
            }
        },
        cx,
    );
}

/// Mutation: delete storage channel.
pub fn mutate_delete_channel(
    qc: &mut QueryClient,
    api: TeldriveApi,
    channel_id: i64,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "delete_channel",
        async move {
            api.call_with_refresh(|client| async move { client.delete_channel(channel_id).await })
                .await
                .map(|_| ())
                .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["channels"], cx);
            }
        },
        cx,
    );
}

/// Mutation: add worker bots.
pub fn mutate_create_bots(
    qc: &mut QueryClient,
    api: TeldriveApi,
    tokens: Vec<String>,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "create_bots",
        async move {
            let idem = Uuid::new_v4();
            let body = BotCreateRequest { tokens };
            api.call_with_refresh(|client| {
                let body = body.clone();
                async move { client.create_bots(&idem, &body).await }
            })
            .await
            .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["bots"], cx);
            }
        },
        cx,
    );
}

/// Mutation: provision all bots across channels.
pub fn mutate_provision_bots(
    qc: &mut QueryClient,
    api: TeldriveApi,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "provision_bots",
        async move {
            let idem = Uuid::new_v4();
            api.call_with_refresh(|client| async move { client.provision_bots(&idem).await })
                .await
                .map(|_| ())
                .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["bots"], cx);
            }
        },
        cx,
    );
}

/// Mutation: delete a worker bot.
pub fn mutate_delete_bot(
    qc: &mut QueryClient,
    api: TeldriveApi,
    bot_id: i64,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "delete_bot",
        async move {
            api.call_with_refresh(|client| async move { client.delete_bot(bot_id).await })
                .await
                .map(|_| ())
                .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["bots"], cx);
            }
        },
        cx,
    );
}

/// Mutation: revoke an active session.
pub fn mutate_revoke_session(
    qc: &mut QueryClient,
    api: TeldriveApi,
    session_id: Uuid,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "revoke_session",
        async move {
            api.call_with_refresh(|client| async move { client.revoke_session(&session_id).await })
                .await
                .map(|_| ())
                .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["sessions"], cx);
            }
        },
        cx,
    );
}

/// Mutation: revoke an API key.
pub fn mutate_revoke_api_key(
    qc: &mut QueryClient,
    api: TeldriveApi,
    api_key_id: Uuid,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "revoke_api_key",
        async move {
            api.call_with_refresh(|client| async move { client.revoke_api_key(&api_key_id).await })
                .await
                .map(|_| ())
                .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["api-keys"], cx);
            }
        },
        cx,
    );
}

/// Mutation: run a periodic job immediately.
pub fn mutate_run_periodic_job(
    qc: &mut QueryClient,
    api: TeldriveApi,
    job_id: String,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "run_periodic_job",
        async move {
            api.call_with_refresh(|client| {
                let job_id = job_id.clone();
                async move { client.run_periodic_job(&job_id).await }
            })
            .await
            .map(|_| ())
            .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["periodic-jobs"], cx);
            }
        },
        cx,
    );
}

/// Mutation: pause or resume a periodic job.
pub fn mutate_toggle_periodic_job(
    qc: &mut QueryClient,
    api: TeldriveApi,
    job_id: String,
    pause: bool,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "toggle_periodic_job",
        async move {
            let res = if pause {
                api.call_with_refresh(|client| {
                    let job_id = job_id.clone();
                    async move { client.pause_periodic_job(&job_id).await }
                })
                .await
            } else {
                api.call_with_refresh(|client| {
                    let job_id = job_id.clone();
                    async move { client.resume_periodic_job(&job_id).await }
                })
                .await
            };
            res.map(|_| ()).map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["periodic-jobs"], cx);
            }
        },
        cx,
    );
}

/// Mutation: delete a periodic job.
pub fn mutate_delete_periodic_job(
    qc: &mut QueryClient,
    api: TeldriveApi,
    job_id: String,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "delete_periodic_job",
        async move {
            api.call_with_refresh(|client| {
                let job_id = job_id.clone();
                async move { client.delete_periodic_job(&job_id).await }
            })
            .await
            .map(|_| ())
            .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["periodic-jobs"], cx);
            }
        },
        cx,
    );
}

/// Mutation: reset periodic jobs to defaults.
pub fn mutate_reset_periodic_jobs(
    qc: &mut QueryClient,
    api: TeldriveApi,
    cx: &mut Context<QueryClient>,
) {
    qc.run_mutation(
        "reset_periodic_jobs",
        async move {
            api.call_with_refresh(|client| async move { client.reset_periodic_jobs().await })
                .await
                .map(|_| ())
                .map_err(api_err)
        },
        |res, qc, cx| {
            if res.is_ok() {
                qc.invalidate_prefix(&["periodic-jobs"], cx);
            }
        },
        cx,
    );
}

/// Direct API call: create a periodic job (returns typed result for inline modal error handling).
pub async fn create_periodic_job_direct(
    api: TeldriveApi,
    body: PeriodicJobCreate,
) -> Result<PeriodicJob, ApiError> {
    api.call_with_refresh(|client| {
        let body = body.clone();
        async move { client.create_periodic_job(&body).await }
    })
    .await
}

/// Direct API call: update an existing periodic job (returns typed result for inline modal error handling).
pub async fn update_periodic_job_direct(
    api: TeldriveApi,
    job_id: String,
    body: PeriodicJobUpdate,
) -> Result<PeriodicJob, ApiError> {
    api.call_with_refresh(|client| {
        let job_id = job_id.clone();
        let body = body.clone();
        async move { client.update_periodic_job(&job_id, &body).await }
    })
    .await
}

/// Hydrate the real `QueryClient` cache with realistic typed `teldrive_api::types::*`
/// OpenAPI structs so every route can be explored/verified even when no local Teldrive
/// server is reachable.
pub fn seed_demo_cache(qc: &mut QueryClient, cx: &mut Context<QueryClient>) {
    let now = Utc::now();

    let me = UserProfile {
        capabilities: vec![
            "system.manageJobs".to_string(),
            "system.manageUsers".to_string(),
            "storage.manageChannels".to_string(),
        ],
        created_at: now - ChronoDuration::days(180),
        display_name: Some("Divyam".to_string()),
        premium: true,
        role: UserRole::Owner,
        user_id: 94827164,
        username: Some("divyam234".to_string()),
    };
    qc.set_query_data(keys::me(), me, cx);

    let mk_file = |name: &str,
                   kind: FileKind,
                   mime: Option<&str>,
                   size: Option<i64>,
                   encrypted: bool,
                   parent_path: &str,
                   status: FileStatus,
                   hours_ago: i64|
     -> FileEntry {
        let ts = now - ChronoDuration::hours(hours_ago);
        FileEntry {
            created_at: ts,
            encryption: encrypted,
            generation: 1,
            hash: None,
            id: Uuid::new_v4(),
            kind,
            mime_type: mime.map(ToString::to_string),
            mod_time: ts,
            name: name.to_string(),
            parent_id: None,
            parent_path: Some(parent_path.to_string()),
            size,
            status,
            updated_at: ts,
        }
    };

    let root_files = vec![
        mk_file("Movies", FileKind::Folder, None, None, false, "/", FileStatus::Active, 2),
        mk_file("NixOS Backups", FileKind::Folder, None, None, true, "/", FileStatus::Active, 5),
        mk_file("Design Assets", FileKind::Folder, None, None, false, "/", FileStatus::Active, 9),
        mk_file(
            "Teldrive-v2-Architecture.pdf",
            FileKind::File,
            Some("application/pdf"),
            Some(14_820_112),
            false,
            "/",
            FileStatus::Active,
            1,
        ),
        mk_file(
            "Interstellar.2014.2160p.REMUX.mkv",
            FileKind::File,
            Some("video/x-matroska"),
            Some(64_218_902_144),
            false,
            "/",
            FileStatus::Active,
            4,
        ),
        mk_file(
            "netcup-zfs-snapshot-2026-12.tar.zst",
            FileKind::File,
            Some("application/zstd"),
            Some(8_412_391_000),
            true,
            "/",
            FileStatus::Active,
            12,
        ),
        mk_file(
            "heroui-gpui-audit-capture.png",
            FileKind::File,
            Some("image/png"),
            Some(2_184_900),
            false,
            "/",
            FileStatus::Active,
            16,
        ),
        mk_file(
            "lofi-coding-session-flac.flac",
            FileKind::File,
            Some("audio/flac"),
            Some(412_880_120),
            false,
            "/",
            FileStatus::Active,
            26,
        ),
    ];

    let default_scope = FilesSearch::default().scope_key();
    qc.set_query_data(
        keys::files(&default_scope),
        ListFilesResponse {
            items: root_files.clone(),
            next_cursor: None,
        },
        cx,
    );

    // Seed demo subfolder contents so clicking folders works cleanly in demo mode.
    let movies_id = root_files[0].id;
    let backups_id = root_files[1].id;
    let design_id = root_files[2].id;
    let demo_subfolders: [(Uuid, &str, Vec<FileEntry>); 3] = [
        (
            movies_id,
            "/Movies",
            vec![
                mk_file(
                    "Dune.Part.Two.2024.2160p.WEB-DL.mkv",
                    FileKind::File,
                    Some("video/x-matroska"),
                    Some(28_410_220_000),
                    false,
                    "/Movies",
                    FileStatus::Active,
                    3,
                ),
                mk_file(
                    "Blade.Runner.2049.HDR10.mkv",
                    FileKind::File,
                    Some("video/x-matroska"),
                    Some(41_120_000_000),
                    true,
                    "/Movies",
                    FileStatus::Active,
                    18,
                ),
            ],
        ),
        (
            backups_id,
            "/NixOS Backups",
            vec![mk_file(
                "lemonades-2026-12-30.zfs.zst",
                FileKind::File,
                Some("application/zstd"),
                Some(12_880_000_000),
                true,
                "/NixOS Backups",
                FileStatus::Active,
                6,
            )],
        ),
        (
            design_id,
            "/Design Assets",
            vec![mk_file(
                "teldrive-brand-kit.svg",
                FileKind::File,
                Some("image/svg+xml"),
                Some(245_120),
                false,
                "/Design Assets",
                FileStatus::Active,
                11,
            )],
        ),
    ];
    for (folder_id, folder_path, mut children) in demo_subfolders {
        for child in &mut children {
            child.parent_id = Some(folder_id);
        }
        let sub_search = FilesSearch {
            path: folder_path.to_string(),
            parent_id: Some(folder_id),
            ..FilesSearch::default()
        };
        qc.set_query_data(
            keys::files(&sub_search.scope_key()),
            ListFilesResponse {
                items: children.clone(),
                next_cursor: None,
            },
            cx,
        );
        qc.set_query_data(
            keys::shared_folder(folder_id),
            ListFilesResponse {
                items: children,
                next_cursor: None,
            },
            cx,
        );
    }

    let recent_scope = FilesSearch::recent().scope_key();
    qc.set_query_data(
        keys::files(&recent_scope),
        ListFilesResponse {
            items: root_files.iter().skip(3).cloned().collect(),
            next_cursor: None,
        },
        cx,
    );

    let bm_scope = FilesSearch::bookmarked().scope_key();
    qc.set_query_data(
        keys::files(&bm_scope),
        ListFilesResponse {
            items: vec![root_files[3].clone(), root_files[4].clone()],
            next_cursor: None,
        },
        cx,
    );

    qc.set_query_data(
        keys::search(&SearchParams::default().scope_key()),
        ListFilesResponse {
            items: root_files.clone(),
            next_cursor: None,
        },
        cx,
    );

    qc.set_query_data(
        keys::admin_users(),
        vec![
            AdminUserSummary {
                created_at: now - ChronoDuration::days(180),
                disabled: false,
                display_name: Some("Divyam".to_string()),
                premium: true,
                role: UserRole::Owner,
                updated_at: now - ChronoDuration::days(1),
                user_id: 94827164,
                username: Some("divyam234".to_string()),
            },
            AdminUserSummary {
                created_at: now - ChronoDuration::days(90),
                disabled: false,
                display_name: Some("Aarav Sharma".to_string()),
                premium: true,
                role: UserRole::Admin,
                updated_at: now - ChronoDuration::days(3),
                user_id: 10042002,
                username: Some("aarav".to_string()),
            },
            AdminUserSummary {
                created_at: now - ChronoDuration::days(30),
                disabled: false,
                display_name: Some("Meera Patel".to_string()),
                premium: false,
                role: UserRole::User,
                updated_at: now - ChronoDuration::days(7),
                user_id: 10042003,
                username: Some("meera".to_string()),
            },
        ],
        cx,
    );

    qc.set_query_data(
        keys::trash(),
        ListFilesResponse {
            items: vec![
                mk_file(
                    "old-build-cache.tar.gz",
                    FileKind::File,
                    Some("application/gzip"),
                    Some(3_920_100_000),
                    false,
                    "/NixOS Backups",
                    FileStatus::Trashed,
                    30,
                ),
                mk_file(
                    "draft-wireframe-v1.fig",
                    FileKind::File,
                    Some("application/octet-stream"),
                    Some(84_210_000),
                    false,
                    "/Design Assets",
                    FileStatus::Trashed,
                    72,
                ),
            ],
            next_cursor: None,
        },
        cx,
    );

    qc.set_query_data(
        keys::shared(),
        vec![root_files[3].clone(), root_files[6].clone()],
        cx,
    );

    qc.set_query_data(
        keys::shared_with_me(),
        vec![
            SharedWithMeEntry {
                file: mk_file(
                    "Q1-Infra-Runbook.pdf",
                    FileKind::File,
                    Some("application/pdf"),
                    Some(4_210_000),
                    false,
                    "/Shared",
                    FileStatus::Active,
                    6,
                ),
                permission: SharePermission::Edit,
            },
            SharedWithMeEntry {
                file: mk_file(
                    "Rust-GPUI-Benchmarks.csv",
                    FileKind::File,
                    Some("text/csv"),
                    Some(1_420_000),
                    false,
                    "/Shared",
                    FileStatus::Active,
                    18,
                ),
                permission: SharePermission::Read,
            },
        ],
        cx,
    );

    let storage = StorageDashboard {
        summary: StorageSummary {
            active_files: 4_812,
            active_folders: 294,
            logical_bytes: 1_842_000_000_000,
            trash_bytes: 4_004_310_000,
            trashed_files: 19,
        },
        cleanup: StorageCleanupStatistics {
            stale_upload_bytes: 1_280_000_000,
            stale_uploads: 3,
            total_reclaimable_bytes: 5_284_310_000,
            trash_bytes: 4_004_310_000,
        },
        categories: vec![
            FileCategoryStatistics {
                category: FileCategory::Video,
                total_files: 612,
                total_size: 1_240_000_000_000,
            },
            FileCategoryStatistics {
                category: FileCategory::Archive,
                total_files: 184,
                total_size: 320_000_000_000,
            },
            FileCategoryStatistics {
                category: FileCategory::Image,
                total_files: 2_410,
                total_size: 145_000_000_000,
            },
            FileCategoryStatistics {
                category: FileCategory::Audio,
                total_files: 980,
                total_size: 89_000_000_000,
            },
            FileCategoryStatistics {
                category: FileCategory::Document,
                total_files: 510,
                total_size: 36_000_000_000,
            },
            FileCategoryStatistics {
                category: FileCategory::Other,
                total_files: 116,
                total_size: 12_000_000_000,
            },
        ],
        channels: vec![
            StorageChannelStatistic {
                channel_id: -1001928374651,
                health: "healthy".to_string(),
                last_checked_at: Some(now - ChronoDuration::minutes(4)),
                name: "Teldrive Primary Vault".to_string(),
                part_count: 14_820,
                selected: true,
                stored_bytes: 1_310_000_000_000,
            },
            StorageChannelStatistic {
                channel_id: -1001884721902,
                health: "healthy".to_string(),
                last_checked_at: Some(now - ChronoDuration::minutes(4)),
                name: "Media Archive #2".to_string(),
                part_count: 6_104,
                selected: false,
                stored_bytes: 532_000_000_000,
            },
        ],
        growth: (0..7)
            .map(|i| StorageGrowthPoint {
                added_bytes: (12 + i * 7) * 1_000_000_000,
                day: NaiveDate::from_ymd_opt(2026, 12, 25 + i as u32).unwrap(),
                logical_bytes: 1_650_000_000_000 + i * 32_000_000_000,
            })
            .collect(),
        activity: vec![
            StorageActivity {
                id: 1,
                label: "Uploaded Interstellar.2014.2160p.REMUX.mkv".to_string(),
                occurred_at: now - ChronoDuration::hours(4),
                resource_id: None,
                resource_type: "file".to_string(),
                type_: "upload".to_string(),
            },
            StorageActivity {
                id: 2,
                label: "Cleaned 4 stale multipart uploads".to_string(),
                occurred_at: now - ChronoDuration::hours(11),
                resource_id: None,
                resource_type: "cleanup".to_string(),
                type_: "maintenance".to_string(),
            },
        ],
    };
    qc.set_query_data(keys::storage_stats(), storage, cx);

    let mut sync_args = serde_json::Map::new();
    sync_args.insert("channelId".into(), serde_json::json!(-1001928374651_i64));
    sync_args.insert("fullRescan".into(), serde_json::json!(true));
    sync_args.insert("batchSize".into(), serde_json::json!(500));

    let mut sync_output = serde_json::Map::new();
    sync_output.insert("scannedMessages".into(), serde_json::json!(11420));
    sync_output.insert("totalMessages".into(), serde_json::json!(14820));
    sync_output.insert("orphanedParts".into(), serde_json::json!(12));

    let mut probe_args = serde_json::Map::new();
    probe_args.insert(
        "filePath".into(),
        serde_json::json!("/Interstellar.2014.2160p.REMUX.mkv"),
    );
    probe_args.insert("generateThumbnail".into(), serde_json::json!(true));

    let mut completed_args = serde_json::Map::new();
    completed_args.insert("olderThanHours".into(), serde_json::json!(24));
    completed_args.insert("dryRun".into(), serde_json::json!(false));

    let mut completed_output = serde_json::Map::new();
    completed_output.insert("deletedUploads".into(), serde_json::json!(4));
    completed_output.insert("reclaimedBytes".into(), serde_json::json!(1280000000_i64));

    let mut retry_args = serde_json::Map::new();
    retry_args.insert("channelId".into(), serde_json::json!(-1001884721902_i64));
    retry_args.insert("messageId".into(), serde_json::json!(88421));

    let running_jobs = vec![
        Job {
            args: sync_args,
            attempt: 1,
            attempted_by: vec!["worker-netcup-01".to_string()],
            completed_at: None,
            created_at: now - ChronoDuration::minutes(6),
            description: Some("Syncing 14,820 channel parts for Primary Vault".to_string()),
            errors: vec![],
            id: "job_9f2a81c0".to_string(),
            max_attempts: 3,
            message: Some("Scanning messages 11,420 / 14,820".to_string()),
            output: sync_output,
            parent_id: None,
            priority: 2,
            queue: "maintenance".to_string(),
            scheduled_at: now - ChronoDuration::minutes(6),
            started_at: Some(now - ChronoDuration::minutes(5)),
            status: JobState::Running,
            tags: vec!["storage".to_string(), "sync".to_string()],
            type_: "channel.sync".to_string(),
        },
        Job {
            args: probe_args,
            attempt: 1,
            attempted_by: vec!["worker-netcup-02".to_string()],
            completed_at: None,
            created_at: now - ChronoDuration::minutes(2),
            description: Some("Computing SHA-256 & thumbnails for recent uploads".to_string()),
            errors: vec![],
            id: "job_4b7e12d9".to_string(),
            max_attempts: 3,
            message: Some("Processing Interstellar.2014.2160p.REMUX.mkv".to_string()),
            output: serde_json::Map::new(),
            parent_id: Some("job_9f2a81c0".to_string()),
            priority: 1,
            queue: "default".to_string(),
            scheduled_at: now - ChronoDuration::minutes(2),
            started_at: Some(now - ChronoDuration::minutes(1)),
            status: JobState::Running,
            tags: vec!["media".to_string()],
            type_: "file.probe".to_string(),
        },
    ];

    let completed_jobs = vec![
        Job {
            args: completed_args,
            attempt: 1,
            attempted_by: vec!["worker-netcup-01".to_string()],
            completed_at: Some(now - ChronoDuration::hours(2)),
            created_at: now - ChronoDuration::hours(2) - ChronoDuration::seconds(48),
            description: Some("Clean stale multipart uploads older than 24h".to_string()),
            errors: vec![],
            id: "job_7c1e04a2".to_string(),
            max_attempts: 3,
            message: Some("Reclaimed 1.19 GB across 4 expired upload sessions".to_string()),
            output: completed_output,
            parent_id: None,
            priority: 2,
            queue: "maintenance".to_string(),
            scheduled_at: now - ChronoDuration::hours(2) - ChronoDuration::seconds(46),
            started_at: Some(now - ChronoDuration::hours(2) - ChronoDuration::seconds(45)),
            status: JobState::Completed,
            tags: vec!["cleanup".to_string()],
            type_: "uploads.cleanup_stale".to_string(),
        },
    ];

    let retryable_jobs = vec![
        Job {
            args: retry_args,
            attempt: 2,
            attempted_by: vec![
                "worker-netcup-01".to_string(),
                "worker-netcup-02".to_string(),
            ],
            completed_at: None,
            created_at: now - ChronoDuration::minutes(18),
            description: Some("Copy encrypted file part to backup channel".to_string()),
            errors: vec![
                JobAttemptError {
                    attempt: 1,
                    at: now - ChronoDuration::minutes(17),
                    error: "Telegram RPC FLOOD_WAIT_42: rate limit exceeded on bot worker-01"
                        .to_string(),
                    trace: Some("mtproto/client.go:412\njobs/copy_part.go:118".to_string()),
                },
                JobAttemptError {
                    attempt: 2,
                    at: now - ChronoDuration::minutes(11),
                    error: "context deadline exceeded waiting for DC4 connection pool".to_string(),
                    trace: None,
                },
            ],
            id: "job_e31a90f4".to_string(),
            max_attempts: 5,
            message: Some("Scheduled automatic backoff retry in 3m".to_string()),
            output: serde_json::Map::new(),
            parent_id: None,
            priority: 1,
            queue: "default".to_string(),
            scheduled_at: now + ChronoDuration::minutes(3),
            started_at: Some(now - ChronoDuration::minutes(12)),
            status: JobState::Retryable,
            tags: vec!["mtproto".to_string(), "replication".to_string()],
            type_: "part.replicate".to_string(),
        },
    ];

    let empty_page = || JobPage {
        meta: JobPageMeta { next_cursor: None },
        tasks: vec![],
    };

    for job in running_jobs
        .iter()
        .chain(completed_jobs.iter())
        .chain(retryable_jobs.iter())
    {
        qc.set_query_data(keys::job_detail(&job.id), job.clone(), cx);
    }

    qc.set_query_data(
        keys::jobs(JobState::Running),
        JobPage {
            meta: JobPageMeta { next_cursor: None },
            tasks: running_jobs,
        },
        cx,
    );
    qc.set_query_data(
        keys::jobs(JobState::Completed),
        JobPage {
            meta: JobPageMeta { next_cursor: None },
            tasks: completed_jobs,
        },
        cx,
    );
    qc.set_query_data(
        keys::jobs(JobState::Retryable),
        JobPage {
            meta: JobPageMeta { next_cursor: None },
            tasks: retryable_jobs,
        },
        cx,
    );
    for st in [
        JobState::Pending,
        JobState::Scheduled,
        JobState::Available,
        JobState::Cancelled,
        JobState::Discarded,
    ] {
        qc.set_query_data(keys::jobs(st), empty_page(), cx);
    }

    qc.set_query_data(
        keys::job_statistics(),
        JobStatistics {
            available: 3,
            cancelled: 1,
            completed: 1_248,
            discarded: 0,
            pending: 2,
            retryable: 1,
            running: 2,
            scheduled: 4,
        },
        cx,
    );

    qc.set_query_data(
        keys::job_queues(),
        JobQueueList {
            queues: vec![
                JobQueue {
                    available: 2,
                    name: "default".to_string(),
                    paused: false,
                    retryable: 0,
                    running: 1,
                    scheduled: 2,
                },
                JobQueue {
                    available: 1,
                    name: "maintenance".to_string(),
                    paused: false,
                    retryable: 1,
                    running: 1,
                    scheduled: 2,
                },
            ],
        },
        cx,
    );

    qc.set_query_data(
        keys::channels(),
        ListChannelsResponse {
            items: vec![
                ChannelSummary {
                    created_at: now - ChronoDuration::days(120),
                    health: ChannelHealth::Healthy,
                    id: -1001928374651,
                    name: "Teldrive Primary Vault".to_string(),
                    selected: true,
                },
                ChannelSummary {
                    created_at: now - ChronoDuration::days(45),
                    health: ChannelHealth::Healthy,
                    id: -1001884721902,
                    name: "Media Archive #2".to_string(),
                    selected: false,
                },
            ],
            next_cursor: None,
        },
        cx,
    );

    qc.set_query_data(
        keys::bots(),
        ListBotsResponse {
            items: vec![
                BotSummary {
                    created_at: now - ChronoDuration::days(120),
                    enabled: true,
                    id: 700192831,
                    username: Some("teldrive_worker_01_bot".to_string()),
                },
                BotSummary {
                    created_at: now - ChronoDuration::days(120),
                    enabled: true,
                    id: 700192832,
                    username: Some("teldrive_worker_02_bot".to_string()),
                },
            ],
            next_cursor: None,
        },
        cx,
    );

    qc.set_query_data(
        keys::sessions(),
        ListSessionsResponse {
            items: vec![SessionSummary {
                created_at: now - ChronoDuration::days(3),
                current: true,
                expires_at: now + ChronoDuration::days(27),
                id: Uuid::new_v4(),
                last_used_at: Some(now - ChronoDuration::minutes(1)),
                revoked_at: None,
            }],
            next_cursor: None,
        },
        cx,
    );

    qc.set_query_data(
        keys::api_keys(),
        ListApiKeysResponse {
            items: vec![ApiKeySummary {
                created_at: now - ChronoDuration::days(14),
                expires_at: None,
                id: Uuid::new_v4(),
                last_used_at: Some(now - ChronoDuration::minutes(12)),
                name: "teldrive-gpui-desktop".to_string(),
                revoked_at: None,
            }],
            next_cursor: None,
        },
        cx,
    );

    qc.set_query_data(
        keys::periodic_jobs(),
        PeriodicJobList {
            jobs: vec![
                PeriodicJob {
                    args: serde_json::Map::new(),
                    created_at: now - ChronoDuration::days(90),
                    cron_expression: "0 */6 * * *".to_string(),
                    cron_timezone: "UTC".to_string(),
                    id: "pjob_cleanup".to_string(),
                    kind: "uploads.cleanup_stale".to_string(),
                    max_attempts: 3,
                    next_run_at: now + ChronoDuration::hours(2),
                    paused: false,
                    paused_at: None,
                    priority: 2,
                    queue: "maintenance".to_string(),
                    tags: vec!["cleanup".to_string()],
                    updated_at: now - ChronoDuration::hours(4),
                },
                PeriodicJob {
                    args: serde_json::Map::new(),
                    created_at: now - ChronoDuration::days(90),
                    cron_expression: "0 3 * * *".to_string(),
                    cron_timezone: "UTC".to_string(),
                    id: "pjob_trash".to_string(),
                    kind: "files.purge_expired_trash".to_string(),
                    max_attempts: 3,
                    next_run_at: now + ChronoDuration::hours(14),
                    paused: false,
                    paused_at: None,
                    priority: 3,
                    queue: "maintenance".to_string(),
                    tags: vec!["trash".to_string()],
                    updated_at: now - ChronoDuration::days(1),
                },
            ],
        },
        cx,
    );
}
