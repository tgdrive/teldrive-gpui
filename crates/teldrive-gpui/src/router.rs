//! Strongly-typed TanStack Router routes & validated search params for Teldrive.
//!
//! Mirrors `teldrive/ui/src/routes/{__root.tsx,-file-search.ts,files.tsx,search.tsx,
//! shared.tsx,shared-with-me.tsx,trash.tsx,storage.tsx,tasks.tsx,_settings.tsx,login.tsx}`.

use teldrive_api::types::{FileCategory, FileKind, FileSort, JobState, SortOrder};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileViewMode {
    #[default]
    List,
    Grid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilesSearch {
    pub path: String,
    pub parent_id: Option<Uuid>,
    pub query: String,
    pub view: FileViewMode,
    pub sort: FileSort,
    pub order: SortOrder,
    pub split: bool,
    pub secondary_path: String,
    pub secondary_parent_id: Option<Uuid>,
    pub bookmarked: bool,
    pub recent: bool,
}

impl Default for FilesSearch {
    fn default() -> Self {
        Self {
            path: "/".to_string(),
            parent_id: None,
            query: String::new(),
            view: FileViewMode::List,
            sort: FileSort::Name,
            order: SortOrder::Asc,
            split: false,
            secondary_path: "/".to_string(),
            secondary_parent_id: None,
            bookmarked: false,
            recent: false,
        }
    }
}

impl FilesSearch {
    pub fn recent() -> Self {
        Self {
            recent: true,
            sort: FileSort::UpdatedAt,
            order: SortOrder::Desc,
            ..Self::default()
        }
    }

    pub fn bookmarked() -> Self {
        Self {
            bookmarked: true,
            ..Self::default()
        }
    }

    pub fn scope_key(&self) -> String {
        let pid = self
            .parent_id
            .map(|id| id.to_string())
            .unwrap_or_default();
        format!(
            "path={}|pid={}|q={}|sort={:?}|order={:?}|bm={}|recent={}",
            self.path, pid, self.query, self.sort, self.order, self.bookmarked, self.recent
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedBrowseParams {
    pub path: String,
    pub parent_id: Option<Uuid>,
    pub view: FileViewMode,
    pub sort: FileSort,
    pub order: SortOrder,
}

impl Default for SharedBrowseParams {
    fn default() -> Self {
        Self {
            path: "/".to_string(),
            parent_id: None,
            view: FileViewMode::List,
            sort: FileSort::Name,
            order: SortOrder::Asc,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchParams {
    pub query: String,
    pub category: Option<FileCategory>,
    pub kind: Option<FileKind>,
    pub encrypted: Option<bool>,
    pub view: FileViewMode,
    pub sort: FileSort,
    pub order: SortOrder,
}

impl Default for SearchParams {
    fn default() -> Self {
        Self {
            query: String::new(),
            category: None,
            kind: None,
            encrypted: None,
            view: FileViewMode::default(),
            sort: FileSort::UpdatedAt,
            order: SortOrder::Desc,
        }
    }
}

impl SearchParams {
    pub fn scope_key(&self) -> String {
        format!(
            "q={}|cat={:?}|kind={:?}|enc={:?}|sort={:?}|order={:?}",
            self.query.trim(),
            self.category,
            self.kind,
            self.encrypted,
            self.sort,
            self.order
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskSearch {
    pub status: JobState,
    pub query: String,
}

impl Default for TaskSearch {
    fn default() -> Self {
        Self {
            status: JobState::Running,
            query: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Overview,
    Users,
    Channels,
    Bots,
    Sessions,
    ApiKeys,
    Uploads,
    Appearance,
    Reader,
    Player,
    PeriodicJobs,
}

impl SettingsTab {
    pub fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Users => "Users",
            Self::Channels => "Channels",
            Self::Bots => "Bots",
            Self::Sessions => "Sessions",
            Self::ApiKeys => "API Keys",
            Self::Uploads => "Uploads",
            Self::Appearance => "Appearance",
            Self::Reader => "Reader",
            Self::Player => "Player",
            Self::PeriodicJobs => "Periodic Jobs",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Overview => "overview",
            Self::Users => "users",
            Self::Channels => "channels",
            Self::Bots => "bots",
            Self::Sessions => "sessions",
            Self::ApiKeys => "api-keys",
            Self::Uploads => "uploads",
            Self::Appearance => "appearance",
            Self::Reader => "reader",
            Self::Player => "player",
            Self::PeriodicJobs => "periodic-jobs",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeldriveRoute {
    Login,
    Files(FilesSearch),
    Search(SearchParams),
    Shared(SharedBrowseParams),
    SharedWithMe(SharedBrowseParams),
    Trash,
    Storage,
    Tasks(TaskSearch),
    TaskDetail { job_id: String },
    Settings(SettingsTab),
}

impl Default for TeldriveRoute {
    fn default() -> Self {
        Self::Files(FilesSearch::default())
    }
}

impl TeldriveRoute {
    pub fn to_url_string(&self) -> String {
        match self {
            Self::Login => "/login".to_string(),
            Self::Files(s) => {
                let mut params = Vec::new();
                if s.path != "/" {
                    params.push(format!("path={}", s.path));
                }
                if s.recent {
                    params.push("recent=true".to_string());
                }
                if s.bookmarked {
                    params.push("bookmarked=true".to_string());
                }
                if s.view == FileViewMode::Grid {
                    params.push("view=grid".to_string());
                }
                if s.split {
                    params.push(format!("split=true&secondaryPath={}", s.secondary_path));
                }
                if !s.query.is_empty() {
                    params.push(format!("query={}", s.query));
                }
                if params.is_empty() {
                    "/files".to_string()
                } else {
                    format!("/files?{}", params.join("&"))
                }
            }
            Self::Search(s) => {
                if s.query.is_empty() {
                    "/search".to_string()
                } else {
                    format!("/search?query={}", s.query)
                }
            }
            Self::Shared(s) => {
                if s.path == "/" {
                    "/shared".to_string()
                } else {
                    format!("/shared?path={}", s.path)
                }
            }
            Self::SharedWithMe(s) => {
                if s.path == "/" {
                    "/shared-with-me".to_string()
                } else {
                    format!("/shared-with-me?path={}", s.path)
                }
            }
            Self::Trash => "/trash".to_string(),
            Self::Storage => "/storage".to_string(),
            Self::Tasks(t) => format!("/tasks?status={:?}", t.status).to_lowercase(),
            Self::TaskDetail { job_id } => format!("/tasks/{job_id}"),
            Self::Settings(tab) => format!("/settings/{}", tab.slug()),
        }
    }

    pub fn from_cli_arg(arg: &str) -> Self {
        match arg {
            "login" => Self::Login,
            "recent" => Self::Files(FilesSearch::recent()),
            "bookmarks" => Self::Files(FilesSearch::bookmarked()),
            "search" => Self::Search(SearchParams::default()),
            "shared" => Self::Shared(SharedBrowseParams::default()),
            "shared-with-me" => Self::SharedWithMe(SharedBrowseParams::default()),
            "trash" => Self::Trash,
            "storage" => Self::Storage,
            "tasks" => Self::Tasks(TaskSearch::default()),
            s if s.starts_with("tasks/") => Self::TaskDetail {
                job_id: s.trim_start_matches("tasks/").to_string(),
            },
            "settings" | "settings/overview" => Self::Settings(SettingsTab::Overview),
            "settings/users" => Self::Settings(SettingsTab::Users),
            "settings/channels" => Self::Settings(SettingsTab::Channels),
            "settings/bots" => Self::Settings(SettingsTab::Bots),
            "settings/sessions" => Self::Settings(SettingsTab::Sessions),
            "settings/api-keys" => Self::Settings(SettingsTab::ApiKeys),
            "settings/uploads" => Self::Settings(SettingsTab::Uploads),
            "settings/appearance" => Self::Settings(SettingsTab::Appearance),
            "settings/reader" => Self::Settings(SettingsTab::Reader),
            "settings/player" => Self::Settings(SettingsTab::Player),
            "settings/periodic-jobs" => Self::Settings(SettingsTab::PeriodicJobs),
            _ => Self::Files(FilesSearch::default()),
        }
    }
}

impl std::hash::Hash for TeldriveRoute {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::mem::discriminant(self).hash(state);
        self.to_url_string().hash(state);
        match self {
            Self::Files(s) => {
                s.scope_key().hash(state);
                s.secondary_parent_id.hash(state);
            }
            Self::Search(s) => s.scope_key().hash(state),
            Self::Shared(s) | Self::SharedWithMe(s) => s.parent_id.hash(state),
            _ => {}
        }
    }
}
