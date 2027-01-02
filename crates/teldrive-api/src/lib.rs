//! OpenAPI 3.0 generated Rust client for Teldrive (`teldrive.openapi.yaml`).
//!
//! Generated at build time via Oxide's `progenitor` from the exact Teldrive
//! OpenAPI 3.0.0 specification (96 paths / 123 operations), wrapped with a
//! persistent cookie jar (for `/v1/auth/cookie/*` sessions + automatic refresh)
//! and normalized `ApiError` retry metadata matching `ui/src/api/errors.ts`.

#![allow(clippy::all, dead_code, unused_imports, non_camel_case_types)]

pub mod generated {
    include!(concat!(env!("OUT_DIR"), "/teldrive_openapi_gen.rs"));
}

#[cfg(feature = "tanstack")]
pub mod ops {
    include!(concat!(env!("OUT_DIR"), "/teldrive_openapi_ops.rs"));
}

#[cfg(feature = "tanstack")]
pub fn api_err_to_query_error(e: ApiError) -> gpui_tanstack::QueryError {
    gpui_tanstack::QueryError {
        status: e.status,
        message: e.message,
        retryable: e.retryable,
        retry_after_seconds: e.retry_after_seconds,
    }
}

pub use generated::{Client, Error as ProgenitorError, ResponseValue, types};

use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use reqwest::cookie::CookieStore;
use reqwest::header::HeaderValue;
use serde::{Deserialize, Serialize};

/// Normalized API error matching Teldrive's `ui/src/api/errors.ts` retry semantics.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{message}")]
pub struct ApiError {
    pub status: Option<u16>,
    pub message: String,
    pub retryable: bool,
    pub retry_after_seconds: Option<u64>,
}

impl ApiError {
    pub fn is_unauthorized(&self) -> bool {
        self.status == Some(401)
    }

    pub fn from_progenitor<T: std::fmt::Debug>(err: ProgenitorError<T>) -> Self {
        match err {
            ProgenitorError::CommunicationError(req_err) => Self {
                status: req_err.status().map(|s| s.as_u16()),
                message: format!("Network error: {req_err}"),
                retryable: true,
                retry_after_seconds: None,
            },
            ProgenitorError::ErrorResponse(resp) => {
                let status = resp.status().as_u16();
                let retry_after = resp
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok());
                let retryable = status == 429 || status >= 500;
                Self {
                    status: Some(status),
                    message: format!("HTTP {status}: {:?}", resp.into_inner()),
                    retryable,
                    retry_after_seconds: retry_after,
                }
            }
            ProgenitorError::UnexpectedResponse(resp) => {
                let status = resp.status().as_u16();
                let retry_after = resp
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok());
                Self {
                    status: Some(status),
                    message: format!("Unexpected HTTP {status}"),
                    retryable: status == 429 || status >= 500,
                    retry_after_seconds: retry_after,
                }
            }
            other => Self {
                status: None,
                message: other.to_string(),
                retryable: false,
                retry_after_seconds: None,
            },
        }
    }

    pub fn network(msg: impl Into<String>) -> Self {
        Self {
            status: None,
            message: msg.into(),
            retryable: true,
            retry_after_seconds: None,
        }
    }
}

/// On-disk persisted session state (`~/.config/teldrive-gpui/session.json`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PersistedSession {
    pub server_url: String,
    #[serde(default)]
    pub cookies: BTreeMap<String, String>,
}

/// Default config path for persisted Teldrive desktop session cookies.
pub fn default_session_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed).join("teldrive-gpui").join("session.json"));
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            let trimmed = appdata.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed).join("teldrive-gpui").join("session.json"));
            }
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let trimmed = profile.trim();
            if !trimmed.is_empty() {
                return Some(
                    PathBuf::from(trimmed)
                        .join(".config")
                        .join("teldrive-gpui")
                        .join("session.json"),
                );
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            let trimmed = home.trim();
            if !trimmed.is_empty() {
                return Some(
                    PathBuf::from(trimmed)
                        .join("Library")
                        .join("Application Support")
                        .join("teldrive-gpui")
                        .join("session.json"),
                );
            }
        }
    }
    std::env::var("HOME")
        .ok()
        .filter(|h| !h.trim().is_empty())
        .map(|h| PathBuf::from(h).join(".config").join("teldrive-gpui").join("session.json"))
}

/// Persistent cookie store implementing `reqwest::cookie::CookieStore`.
///
/// Automatically captures `Set-Cookie` headers from login, QR poll, and
/// `/v1/auth/cookie/refresh` responses, persists them to disk, and attaches
/// them to outgoing requests matching the configured Teldrive host.
#[derive(Debug)]
pub struct PersistentCookieJar {
    server_url: RwLock<String>,
    cookies: RwLock<BTreeMap<String, String>>,
    path: Option<PathBuf>,
}

impl PersistentCookieJar {
    pub fn new(server_url: impl Into<String>, path: Option<PathBuf>) -> Self {
        Self {
            server_url: RwLock::new(server_url.into()),
            cookies: RwLock::new(BTreeMap::new()),
            path,
        }
    }

    pub fn load_or_default(fallback_url: &str, path: Option<PathBuf>) -> (Self, String) {
        if let Some(ref p) = path {
            if let Ok(bytes) = std::fs::read(p) {
                if let Ok(saved) = serde_json::from_slice::<PersistedSession>(&bytes) {
                    let url = if saved.server_url.trim().is_empty() {
                        fallback_url.to_string()
                    } else {
                        saved.server_url
                    };
                    let jar = Self {
                        server_url: RwLock::new(url.clone()),
                        cookies: RwLock::new(saved.cookies),
                        path,
                    };
                    return (jar, url);
                }
            }
        }
        let url = fallback_url.to_string();
        (Self::new(url.clone(), path), url)
    }

    fn persist(&self) {
        let Some(ref path) = self.path else {
            return;
        };
        let server_url = self
            .server_url
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        let cookies = self
            .cookies
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        let session = PersistedSession {
            server_url,
            cookies,
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_vec_pretty(&session) {
            if std::fs::write(path, json).is_ok() {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
                }
            }
        }
    }

    pub fn set_server_url(&self, new_url: &str) {
        let new_host = reqwest::Url::parse(new_url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_lowercase));
        let host_changed = if let Ok(mut guard) = self.server_url.write() {
            let old_host = reqwest::Url::parse(&guard)
                .ok()
                .and_then(|u| u.host_str().map(str::to_lowercase));
            let changed = old_host.is_some() && new_host.is_some() && old_host != new_host;
            *guard = new_url.to_string();
            changed
        } else {
            false
        };
        if host_changed {
            if let Ok(mut cookies) = self.cookies.write() {
                cookies.clear();
            }
        }
        self.persist();
    }

    pub fn clear(&self) {
        if let Ok(mut cookies) = self.cookies.write() {
            cookies.clear();
        }
        self.persist();
    }

    pub fn has_cookies(&self) -> bool {
        self.cookies.read().map(|c| !c.is_empty()).unwrap_or(false)
    }

    pub fn has_cookie(&self, name: &str) -> bool {
        self.cookies
            .read()
            .map(|c| c.contains_key(name))
            .unwrap_or(false)
    }

    pub fn cookie_names(&self) -> Vec<String> {
        self.cookies
            .read()
            .map(|c| c.keys().cloned().collect())
            .unwrap_or_default()
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Parse cookies from a user-pasted string (Cookie header, Set-Cookie lines,
    /// JSON export, or Netscape cookie format) and persist them.
    pub fn import_cookie_string(&self, raw: &str) -> Result<Vec<String>, String> {
        let parsed = parse_cookie_input(raw)?;
        let names: Vec<String> = parsed.keys().cloned().collect();
        if let Ok(mut guard) = self.cookies.write() {
            for (k, v) in parsed {
                guard.insert(k, v);
            }
        }
        self.persist();
        Ok(names)
    }

    fn host_matches(&self, url: &reqwest::Url) -> bool {
        let Ok(guard) = self.server_url.read() else {
            return false;
        };
        let Ok(configured) = reqwest::Url::parse(&guard) else {
            return true;
        };
        match (configured.host_str(), url.host_str()) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            _ => true,
        }
    }
}

impl CookieStore for PersistentCookieJar {
    fn set_cookies(
        &self,
        cookie_headers: &mut dyn Iterator<Item = &HeaderValue>,
        url: &reqwest::Url,
    ) {
        if !self.host_matches(url) {
            return;
        }
        let mut changed = false;
        if let Ok(mut guard) = self.cookies.write() {
            for hv in cookie_headers {
                let Ok(raw) = hv.to_str() else {
                    continue;
                };
                let mut parts = raw.split(';');
                let Some(pair) = parts.next() else {
                    continue;
                };
                let Some((name_raw, val_raw)) = pair.split_once('=') else {
                    continue;
                };
                let name = name_raw.trim();
                let val = val_raw.trim();
                if name.is_empty() {
                    continue;
                }
                let mut expired = val.is_empty();
                for attr in parts {
                    let attr = attr.trim();
                    if let Some((ak, av)) = attr.split_once('=') {
                        if ak.trim().eq_ignore_ascii_case("max-age")
                            && av.trim().parse::<i64>().map(|n| n <= 0).unwrap_or(false)
                        {
                            expired = true;
                        } else if ak.trim().eq_ignore_ascii_case("expires")
                            && av.contains("1970")
                        {
                            expired = true;
                        }
                    }
                }
                if expired {
                    if guard.remove(name).is_some() {
                        changed = true;
                    }
                } else {
                    let prev = guard.insert(name.to_string(), val.to_string());
                    if prev.as_deref() != Some(val) {
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.persist();
        }
    }

    fn cookies(&self, url: &reqwest::Url) -> Option<HeaderValue> {
        if !self.host_matches(url) {
            return None;
        }
        let guard = self.cookies.read().ok()?;
        if guard.is_empty() {
            return None;
        }
        let joined = guard
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ");
        HeaderValue::from_str(&joined).ok()
    }
}

/// Parse user-supplied cookies from:
/// - JSON array (`[{"name":"teldrive_access","value":"..."}, ...]`) or JSON object (`{"teldrive_access":"..."}`)
/// - `Set-Cookie: name=value; ...` lines
/// - `Cookie: name=value; name2=value2` header or bare `name=value; name2=value2`
/// - Netscape cookie file lines (7 tab-separated fields)
pub fn parse_cookie_input(raw: &str) -> Result<BTreeMap<String, String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Paste your Teldrive cookies first.".to_string());
    }

    let mut out = BTreeMap::new();

    // 1. JSON array or object (Cookie-Editor / EditThisCookie / custom JSON)
    if trimmed.starts_with('[') || trimmed.starts_with('{') {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
            match val {
                serde_json::Value::Array(items) => {
                    for item in items {
                        if let (Some(name), Some(value)) = (
                            item.get("name").and_then(|v| v.as_str()),
                            item.get("value").and_then(|v| v.as_str()),
                        ) {
                            let n = name.trim();
                            let v = value.trim();
                            if !n.is_empty() && !v.is_empty() {
                                out.insert(n.to_string(), v.to_string());
                            }
                        }
                    }
                }
                serde_json::Value::Object(map) => {
                    if let (Some(name), Some(value)) = (
                        map.get("name").and_then(|v| v.as_str()),
                        map.get("value").and_then(|v| v.as_str()),
                    ) {
                        let n = name.trim();
                        let v = value.trim();
                        if !n.is_empty() && !v.is_empty() {
                            out.insert(n.to_string(), v.to_string());
                        }
                    } else {
                        for (k, v) in map {
                            if let Some(s) = v.as_str() {
                                let k = k.trim();
                                let s = s.trim();
                                if !k.is_empty() && !s.is_empty() {
                                    out.insert(k.to_string(), s.to_string());
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
            if !out.is_empty() {
                return Ok(out);
            }
        }
    }

    const COOKIE_ATTRS: &[&str] = &[
        "path",
        "domain",
        "expires",
        "max-age",
        "samesite",
        "secure",
        "httponly",
        "priority",
        "partitioned",
    ];

    for line in trimmed.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // Netscape format (7 tab-separated columns)
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() >= 7 {
            let name = cols[5].trim();
            let val = cols[6].trim();
            if !name.is_empty() && !val.is_empty() {
                out.insert(name.to_string(), val.to_string());
                continue;
            }
        }

        // Strip optional leading `Cookie:` or `Set-Cookie:` prefix
        let body = if line.len() >= 11 && line[..11].eq_ignore_ascii_case("set-cookie:") {
            // Only take the first `name=value` before `;`
            line[11..].trim().split(';').next().unwrap_or("")
        } else if line.len() >= 7 && line[..7].eq_ignore_ascii_case("cookie:") {
            line[7..].trim()
        } else {
            line
        };

        for part in body.split(';') {
            let part = part.trim();
            if let Some((k, v)) = part.split_once('=') {
                let k = k.trim();
                let v = v.trim();
                if k.is_empty() || v.is_empty() {
                    continue;
                }
                if COOKIE_ATTRS.iter().any(|a| k.eq_ignore_ascii_case(a)) {
                    continue;
                }
                out.insert(k.to_string(), v.to_string());
            }
        }
    }

    if out.is_empty() {
        return Err(
            "No valid cookies found. Paste a Cookie header (e.g. teldrive_access=...; teldrive_refresh=...) or JSON export."
                .to_string(),
        );
    }

    Ok(out)
}

/// High-level Teldrive API handle carrying the generated Progenitor `Client`,
/// persistent cookie jar (for `/v1/auth/cookie/*` sessions), and single-flight
/// cookie refresh lock.
#[derive(Clone)]
pub struct TeldriveApi {
    base_url: String,
    cookies: Arc<PersistentCookieJar>,
    refresh_lock: Arc<tokio::sync::Mutex<()>>,
    http: reqwest::Client,
    streaming_http: reqwest::Client,
    client: Client,
}

impl TeldriveApi {
    /// Normalize a user-supplied Teldrive server URL so `/api` is automatically
    /// appended when missing (matching `servers: [{ url: /api }]` in `teldrive.openapi.yaml`).
    pub fn normalize_base_url(raw: &str) -> String {
        let trimmed = raw.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            return "http://127.0.0.1:8080/api".to_string();
        }
        if trimmed.ends_with("/api") {
            trimmed.to_string()
        } else {
            format!("{trimmed}/api")
        }
    }

    pub fn new(base_url: impl Into<String>) -> Self {
        let base_url = Self::normalize_base_url(&base_url.into());
        let cookies = Arc::new(PersistentCookieJar::new(base_url.clone(), None));
        let (client, http, streaming_http) = Self::build_client(&base_url, cookies.clone());
        Self {
            base_url,
            cookies,
            refresh_lock: Arc::new(tokio::sync::Mutex::new(())),
            http,
            streaming_http,
            client,
        }
    }

    /// Load persisted `server_url` + cookies from disk (`~/.config/teldrive-gpui/session.json`),
    /// falling back to `TELDRIVE_API_URL` or `http://127.0.0.1:8080`.
    pub fn from_persisted_or_env() -> Self {
        let env_url = std::env::var("TELDRIVE_API_URL")
            .ok()
            .filter(|s| !s.trim().is_empty());
        let fallback = env_url
            .clone()
            .unwrap_or_else(|| "http://127.0.0.1:8080".to_string());
        let path = default_session_path();
        let (jar, saved_url) = PersistentCookieJar::load_or_default(&fallback, path);
        let chosen = env_url.unwrap_or(saved_url);
        let base_url = Self::normalize_base_url(&chosen);
        jar.set_server_url(&base_url);
        let cookies = Arc::new(jar);
        let (client, http, streaming_http) = Self::build_client(&base_url, cookies.clone());
        Self {
            base_url,
            cookies,
            refresh_lock: Arc::new(tokio::sync::Mutex::new(())),
            http,
            streaming_http,
            client,
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Server root URL without the trailing `/api` suffix for display in inputs.
    pub fn display_server_url(&self) -> &str {
        self.base_url.strip_suffix("/api").unwrap_or(&self.base_url)
    }

    pub fn with_server_url(&self, server_url: impl Into<String>) -> Self {
        let base_url = Self::normalize_base_url(&server_url.into());
        self.cookies.set_server_url(&base_url);
        let (client, http, streaming_http) = Self::build_client(&base_url, self.cookies.clone());
        Self {
            base_url,
            cookies: self.cookies.clone(),
            refresh_lock: self.refresh_lock.clone(),
            http,
            streaming_http,
            client,
        }
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    pub fn import_cookies(&self, raw: &str) -> Result<Vec<String>, String> {
        self.cookies.import_cookie_string(raw)
    }

    pub fn clear_cookies(&self) {
        self.cookies.clear();
    }

    pub fn has_session_cookies(&self) -> bool {
        self.cookies.has_cookies()
    }

    pub fn has_refresh_cookie(&self) -> bool {
        self.cookies.has_cookie("teldrive_refresh")
    }

    pub fn cookie_names(&self) -> Vec<String> {
        self.cookies.cookie_names()
    }

    pub fn session_path(&self) -> Option<&Path> {
        self.cookies.path()
    }

    /// Rotate session cookies via `POST /v1/auth/cookie/refresh` under a single-flight lock.
    /// `PersistentCookieJar` automatically captures and persists the rotated `Set-Cookie` headers.
    pub async fn refresh_cookie_session(&self) -> Result<types::CookieSession, ApiError> {
        let _guard = self.refresh_lock.lock().await;
        self.client
            .refresh_cookie_session()
            .await
            .map(|r| r.into_inner())
            .map_err(ApiError::from_progenitor)
    }

    /// Revoke the server cookie session and clear locally persisted cookies.
    pub async fn logout_cookie_session(&self) -> Result<(), ApiError> {
        let res = self
            .client
            .logout_cookie_session()
            .await
            .map(|_| ())
            .map_err(ApiError::from_progenitor);
        self.cookies.clear();
        res
    }

    /// Execute an API call and transparently refresh + retry once on `401 Unauthorized`
    /// whenever a `teldrive_refresh` cookie is available.
    pub async fn call_with_refresh<T, E, F, Fut>(&self, mut op: F) -> Result<T, ApiError>
    where
        E: std::fmt::Debug,
        F: FnMut(Client) -> Fut,
        Fut: Future<Output = Result<ResponseValue<T>, ProgenitorError<E>>>,
    {
        match op(self.client.clone()).await {
            Ok(resp) => Ok(resp.into_inner()),
            Err(err) => {
                let api_err = ApiError::from_progenitor(err);
                if api_err.is_unauthorized() && self.has_refresh_cookie() {
                    self.refresh_cookie_session().await?;
                    op(self.client.clone())
                        .await
                        .map(|r| r.into_inner())
                        .map_err(ApiError::from_progenitor)
                } else {
                    Err(api_err)
                }
            }
        }
    }

    #[cfg(feature = "tanstack")]
    pub fn execute_query_op<T, F>(
        &self,
        op: F,
    ) -> gpui_tanstack::BoxFuture<'static, Result<T, gpui_tanstack::QueryError>>
    where
        T: Send + 'static,
        F: Fn(Client) -> gpui_tanstack::BoxFuture<'static, Result<T, gpui_tanstack::QueryError>>
            + Send
            + Sync
            + 'static,
    {
        let api = self.clone();
        Box::pin(async move {
            match op(api.client.clone()).await {
                Ok(v) => Ok(v),
                Err(err) => {
                    if err.status == Some(401) && api.has_refresh_cookie() {
                        api.refresh_cookie_session()
                            .await
                            .map_err(api_err_to_query_error)?;
                        op(api.client.clone()).await
                    } else {
                        Err(err)
                    }
                }
            }
        })
    }

    /// Fetch the authenticated user's Telegram profile photo from `GET /v1/me/photo`,
    /// transparently refreshing the cookie session on `401 Unauthorized`.
    /// Returns `Ok(None)` when no photo is set (404/204/empty).
    pub async fn fetch_profile_photo(&self) -> Result<Option<(Vec<u8>, Option<String>)>, ApiError> {
        let url = format!("{}/v1/me/photo", self.base_url.trim_end_matches('/'));
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| ApiError::network(format!("Network error: {e}")))?;

        let resp =
            if resp.status() == reqwest::StatusCode::UNAUTHORIZED && self.has_refresh_cookie() {
                self.refresh_cookie_session().await?;
                self.http
                    .get(&url)
                    .send()
                    .await
                    .map_err(|e| ApiError::network(format!("Network error: {e}")))?
            } else {
                resp
            };

        let status = resp.status();
        if status == reqwest::StatusCode::NOT_FOUND || status == reqwest::StatusCode::NO_CONTENT {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(ApiError {
                status: Some(status.as_u16()),
                message: format!("HTTP {}", status.as_u16()),
                retryable: status.as_u16() == 429 || status.as_u16() >= 500,
                retry_after_seconds: None,
            });
        }
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| ApiError::network(format!("Failed to read profile photo: {e}")))?;
        if bytes.is_empty() {
            return Ok(None);
        }
        Ok(Some((bytes.to_vec(), content_type)))
    }

    /// Build a raw `Cookie` header value (`k1=v1; k2=v2`) for external media
    /// engines (like `libmpv`) that authenticate against the configured server.
    pub fn cookie_header_for_server(&self) -> Option<String> {
        let url = reqwest::Url::parse(&self.base_url).ok()?;
        let hv = self.cookies.cookies(&url)?;
        hv.to_str().ok().map(|s| s.to_string())
    }

    /// Server origin URL without the trailing `/api` suffix (for public `/share/{token}` URLs).
    pub fn origin_url(&self) -> String {
        let trimmed = self.base_url.trim_end_matches('/');
        trimmed
            .strip_suffix("/api")
            .unwrap_or(trimmed)
            .to_string()
    }

    /// Percent-encode a single URL path segment (matching JS `encodeURIComponent`).
    fn encode_path_segment(s: &str) -> String {
        s.bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect()
    }

    /// Authenticated content streaming URL for a file (`GET /api/v1/files/{id}/content/{name}`).
    pub fn file_content_url(&self, file_id: uuid::Uuid, file_name: &str) -> String {
        let encoded = Self::encode_path_segment(file_name);
        format!(
            "{}/v1/files/{file_id}/content/{encoded}",
            self.base_url.trim_end_matches('/')
        )
    }

    /// Authenticated direct download URL for a file (`GET /api/v1/files/{id}/content/{name}?download=1`).
    pub fn file_download_url(&self, file_id: uuid::Uuid, file_name: &str) -> String {
        format!("{}?download=1", self.file_content_url(file_id, file_name))
    }

    /// Public share content URL (`GET /api/v1/public/shares/{token}/content/{name}` or nested file).
    pub fn public_share_content_url(
        &self,
        token: &str,
        file_id: Option<uuid::Uuid>,
        file_name: &str,
    ) -> String {
        let base = self.base_url.trim_end_matches('/');
        let tok = Self::encode_path_segment(token);
        let name = Self::encode_path_segment(file_name);
        match file_id {
            Some(fid) => format!("{base}/v1/public/shares/{tok}/files/{fid}/content/{name}"),
            None => format!("{base}/v1/public/shares/{tok}/content/{name}"),
        }
    }

    /// Fetch raw file bytes from `GET /v1/files/{file_id}/content` with transparent
    /// `401 Unauthorized` cookie refresh. When `max_bytes` is `Some(limit)`, a
    /// `Range: bytes=0-{limit-1}` header is sent so large files aren't downloaded in full.
    pub async fn fetch_file_bytes(
        &self,
        file_id: uuid::Uuid,
        max_bytes: Option<usize>,
    ) -> Result<(Vec<u8>, Option<String>), ApiError> {
        let url = format!(
            "{}/v1/files/{file_id}/content",
            self.base_url.trim_end_matches('/')
        );
        let send_once = || {
            let mut req = self.http.get(&url);
            if let Some(limit) = max_bytes {
                if limit > 0 {
                    req = req.header(reqwest::header::RANGE, format!("bytes=0-{}", limit - 1));
                }
            }
            req.send()
        };

        let resp = send_once()
            .await
            .map_err(|e| ApiError::network(format!("Network error: {e}")))?;

        let resp = if resp.status() == reqwest::StatusCode::UNAUTHORIZED
            && self.has_refresh_cookie()
        {
            self.refresh_cookie_session().await?;
            send_once()
                .await
                .map_err(|e| ApiError::network(format!("Network error: {e}")))?
        } else {
            resp
        };

        let status = resp.status();
        if !status.is_success() {
            return Err(ApiError {
                status: Some(status.as_u16()),
                message: format!("HTTP {}", status.as_u16()),
                retryable: status.as_u16() == 429 || status.as_u16() >= 500,
                retry_after_seconds: None,
            });
        }
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| ApiError::network(format!("Failed to read file bytes: {e}")))?;
        let mut out = bytes.to_vec();
        if let Some(limit) = max_bytes {
            if out.len() > limit {
                out.truncate(limit);
            }
        }
        Ok((out, content_type))
    }

    /// Fetch a resized thumbnail from `GET /v1/files/{id}/content/{name}?w={width}&q=80&v={gen}`.
    pub async fn fetch_thumbnail_bytes(
        &self,
        file_id: uuid::Uuid,
        file_name: &str,
        width: u32,
        generation: i64,
    ) -> Result<Option<Vec<u8>>, ApiError> {
        let base = self.file_content_url(file_id, file_name);
        let url = format!("{base}?w={width}&q=80&v={generation}");
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| ApiError::network(format!("Thumbnail error: {e}")))?;
        let resp = if resp.status() == reqwest::StatusCode::UNAUTHORIZED
            && self.has_refresh_cookie()
        {
            self.refresh_cookie_session().await?;
            self.http
                .get(&url)
                .send()
                .await
                .map_err(|e| ApiError::network(format!("Thumbnail error: {e}")))?
        } else {
            resp
        };
        let status = resp.status();
        if status == reqwest::StatusCode::NOT_FOUND
            || status == reqwest::StatusCode::NO_CONTENT
            || status == reqwest::StatusCode::UNSUPPORTED_MEDIA_TYPE
        {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(ApiError {
                status: Some(status.as_u16()),
                message: format!("HTTP {}", status.as_u16()),
                retryable: status.as_u16() == 429 || status.as_u16() >= 500,
                retry_after_seconds: None,
            });
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| ApiError::network(format!("Thumbnail read error: {e}")))?;
        if bytes.is_empty() {
            return Ok(None);
        }
        Ok(Some(bytes.to_vec()))
    }

    /// Stream-download a file to `dest` (via a `.part` temp file + atomic rename) with live
    /// progress reporting and cancellation support.
    pub async fn download_file_to_path<F>(
        &self,
        file_id: uuid::Uuid,
        file_name: &str,
        dest: &Path,
        cancel: Arc<std::sync::atomic::AtomicBool>,
        on_progress: F,
    ) -> Result<u64, ApiError>
    where
        F: FnMut(u64, Option<u64>),
    {

        let url = self.file_content_url(file_id, file_name);
        self.stream_url_to_path(&url, None, dest, cancel, on_progress)
            .await
    }

    /// Stream-download a public share file to `dest`, passing optional `X-Share-Password`.
    pub async fn download_public_share_to_path<F>(
        &self,
        token: &str,
        nested_file_id: Option<uuid::Uuid>,
        file_name: &str,
        password: Option<&str>,
        dest: &Path,
        cancel: Arc<std::sync::atomic::AtomicBool>,
        on_progress: F,
    ) -> Result<u64, ApiError>
    where
        F: FnMut(u64, Option<u64>),
    {
        let url = format!(
            "{}?download=1",
            self.public_share_content_url(token, nested_file_id, file_name)
        );
        self.stream_url_to_path(&url, password, dest, cancel, on_progress)
            .await
    }

    async fn stream_url_to_path<F>(
        &self,
        url: &str,
        share_password: Option<&str>,
        dest: &Path,
        cancel: Arc<std::sync::atomic::AtomicBool>,
        mut on_progress: F,
    ) -> Result<u64, ApiError>
    where
        F: FnMut(u64, Option<u64>),
    {
        use std::io::Write;
        use std::sync::atomic::Ordering;

        let build_req = || {
            let mut req = self.streaming_http.get(url);
            if let Some(pw) = share_password {
                if !pw.is_empty() {
                    req = req.header("X-Share-Password", pw);
                }
            }
            req
        };

        let resp = build_req()
            .send()
            .await
            .map_err(|e| ApiError::network(format!("Download error: {e}")))?;
        let mut resp = if resp.status() == reqwest::StatusCode::UNAUTHORIZED
            && share_password.is_none()
            && self.has_refresh_cookie()
        {
            self.refresh_cookie_session().await?;
            build_req()
                .send()
                .await
                .map_err(|e| ApiError::network(format!("Download error: {e}")))?
        } else {
            resp
        };
        let status = resp.status();
        if !status.is_success() {
            return Err(ApiError {
                status: Some(status.as_u16()),
                message: format!("HTTP {}", status.as_u16()),
                retryable: status.as_u16() == 429 || status.as_u16() >= 500,
                retry_after_seconds: None,
            });
        }
        let total = resp.content_length();
        if let Some(parent) = dest.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp_path = dest.with_extension(format!(
            "{}.part",
            dest.extension()
                .and_then(|e| e.to_str())
                .unwrap_or("teldrive")
        ));
        let file = std::fs::File::create(&tmp_path)
            .map_err(|e| ApiError::network(format!("Cannot create file: {e}")))?;
        let mut writer = std::io::BufWriter::with_capacity(256 * 1024, file);
        let mut written: u64 = 0;
        on_progress(0, total);
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| ApiError::network(format!("Stream error: {e}")))?
        {
            if cancel.load(Ordering::Relaxed) {
                drop(writer);
                let _ = std::fs::remove_file(&tmp_path);
                return Err(ApiError {
                    status: None,
                    message: "Cancelled".to_string(),
                    retryable: false,
                    retry_after_seconds: None,
                });
            }
            writer
                .write_all(&chunk)
                .map_err(|e| ApiError::network(format!("Write error: {e}")))?;
            written = written.saturating_add(chunk.len() as u64);
            on_progress(written, total);
        }
        writer
            .flush()
            .map_err(|e| ApiError::network(format!("Flush error: {e}")))?;
        drop(writer);
        if std::fs::rename(&tmp_path, dest).is_err() {
            std::fs::copy(&tmp_path, dest)
                .map_err(|e| ApiError::network(format!("Finalize error: {e}")))?;
            let _ = std::fs::remove_file(&tmp_path);
        }
        Ok(written)
    }

    /// Upload a single multipart chunk via `PUT /v1/uploads/{uploadId}/parts/{partNo}` with
    /// transparent `401 Unauthorized` refresh.
    pub async fn upload_part_bytes(
        &self,
        upload_id: uuid::Uuid,
        part_no: i32,
        bytes: Vec<u8>,
    ) -> Result<(), ApiError> {
        let url = format!(
            "{}/v1/uploads/{upload_id}/parts/{part_no}",
            self.base_url.trim_end_matches('/')
        );
        let len = bytes.len();
        let resp = self
            .streaming_http
            .put(&url)
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .header(reqwest::header::CONTENT_LENGTH, len)
            .body(bytes.clone())
            .send()
            .await
            .map_err(|e| ApiError::network(format!("Upload part error: {e}")))?;
        let resp = if resp.status() == reqwest::StatusCode::UNAUTHORIZED
            && self.has_refresh_cookie()
        {
            self.refresh_cookie_session().await?;
            self.streaming_http
                .put(&url)
                .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
                .header(reqwest::header::CONTENT_LENGTH, len)
                .body(bytes)
                .send()
                .await
                .map_err(|e| ApiError::network(format!("Upload part error: {e}")))?
        } else {
            resp
        };
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ApiError {
                status: Some(status.as_u16()),
                message: if body.is_empty() {
                    format!("HTTP {}", status.as_u16())
                } else {
                    format!("HTTP {}: {}", status.as_u16(), body)
                },
                retryable: status.as_u16() == 429 || status.as_u16() >= 500,
                retry_after_seconds: None,
            });
        }
        Ok(())
    }

    fn build_client(
        base_url: &str,
        cookies: Arc<PersistentCookieJar>,
    ) -> (Client, reqwest::Client, reqwest::Client) {
        let mut default_headers = reqwest::header::HeaderMap::new();
        default_headers.insert(
            reqwest::header::HeaderName::from_static("sec-fetch-site"),
            HeaderValue::from_static("same-origin"),
        );
        if let Some(origin) = origin_from_base_url(base_url) {
            if let Ok(val) = HeaderValue::from_str(&origin) {
                default_headers.insert(reqwest::header::ORIGIN, val);
            }
        }
        let http = reqwest::Client::builder()
            .cookie_provider(cookies.clone())
            .default_headers(default_headers.clone())
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .expect("failed to build reqwest client");
        let streaming_http = reqwest::Client::builder()
            .cookie_provider(cookies)
            .default_headers(default_headers)
            .connect_timeout(std::time::Duration::from_secs(30))
            .build()
            .expect("failed to build streaming reqwest client");
        let client = Client::new_with_client(base_url, http.clone());
        (client, http, streaming_http)
    }
}

/// Extract `<scheme>://<host>[:<port>]` from a Teldrive server URL for same-origin CSRF checks
/// (`browserCSRFMiddleware` in Teldrive requires a matching `Origin` header on cookie-auth mutations).
fn origin_from_base_url(base_url: &str) -> Option<String> {
    let url = reqwest::Url::parse(base_url).ok()?;
    let host = url.host_str()?;
    match url.port() {
        Some(port) => Some(format!("{}://{}:{}", url.scheme(), host, port)),
        None => Some(format!("{}://{}", url.scheme(), host)),
    }
}

/// Generate a fresh UUID v4 `Idempotency-Key` header value (matching `newIdempotencyKey()`).
pub fn new_idempotency_key() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[cfg(feature = "tanstack")]
impl gpui_tanstack::OpenApiExecutor for TeldriveApi {
    type Client = Client;

    fn execute<T, F>(
        &self,
        op: F,
    ) -> gpui_tanstack::BoxFuture<'static, Result<T, gpui_tanstack::QueryError>>
    where
        T: Send + 'static,
        F: Fn(Self::Client) -> gpui_tanstack::BoxFuture<'static, Result<T, gpui_tanstack::QueryError>>
            + Send
            + Sync
            + 'static,
    {
        self.execute_query_op(op)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_origin_from_base_url() {
        assert_eq!(
            origin_from_base_url("https://teldrive.bhunter.tech/api"),
            Some("https://teldrive.bhunter.tech".to_string())
        );
        assert_eq!(
            origin_from_base_url("http://127.0.0.1:8080/api"),
            Some("http://127.0.0.1:8080".to_string())
        );
    }

    #[test]
    fn normalizes_base_url_with_api_prefix() {
        assert_eq!(
            TeldriveApi::normalize_base_url("https://teldrive.bhunter.tech/"),
            "https://teldrive.bhunter.tech/api"
        );
        assert_eq!(
            TeldriveApi::normalize_base_url("https://teldrive.bhunter.tech"),
            "https://teldrive.bhunter.tech/api"
        );
        assert_eq!(
            TeldriveApi::normalize_base_url("https://teldrive.bhunter.tech/api"),
            "https://teldrive.bhunter.tech/api"
        );
        assert_eq!(
            TeldriveApi::normalize_base_url("https://teldrive.bhunter.tech/api/"),
            "https://teldrive.bhunter.tech/api"
        );
    }

    #[test]
    fn parses_cookie_header_and_json_formats() {
        let parsed = parse_cookie_input(
            "Cookie: teldrive_access=abc.123; teldrive_refresh=def.456; Path=/; HttpOnly",
        )
        .expect("parse cookie header");
        assert_eq!(parsed.get("teldrive_access").map(String::as_str), Some("abc.123"));
        assert_eq!(parsed.get("teldrive_refresh").map(String::as_str), Some("def.456"));
        assert!(!parsed.contains_key("Path"));

        let json_parsed = parse_cookie_input(
            r#"[{"name":"teldrive_access","value":"tok1"},{"name":"teldrive_refresh","value":"tok2"}]"#,
        )
        .expect("parse json cookies");
        assert_eq!(json_parsed.get("teldrive_access").map(String::as_str), Some("tok1"));
        assert_eq!(json_parsed.get("teldrive_refresh").map(String::as_str), Some("tok2"));
    }

    #[test]
    fn persistent_cookie_jar_saves_and_reloads() {
        let tmp = std::env::temp_dir().join(format!("teldrive_test_{}.json", uuid::Uuid::new_v4()));
        let jar = PersistentCookieJar::new("https://teldrive.bhunter.tech/api", Some(tmp.clone()));
        let url = reqwest::Url::parse("https://teldrive.bhunter.tech/api/v1/auth/cookie/refresh")
            .unwrap();
        let h1 = HeaderValue::from_static("teldrive_access=new_acc; Path=/; HttpOnly; Secure");
        let h2 = HeaderValue::from_static("teldrive_refresh=new_ref; Path=/; HttpOnly; Secure");
        let mut iter = [&h1, &h2].into_iter();
        jar.set_cookies(&mut iter, &url);

        let (reloaded, saved_url) =
            PersistentCookieJar::load_or_default("http://127.0.0.1:8080/api", Some(tmp.clone()));
        assert_eq!(saved_url, "https://teldrive.bhunter.tech/api");
        assert!(reloaded.has_cookie("teldrive_access"));
        assert!(reloaded.has_cookie("teldrive_refresh"));
        let header = reloaded.cookies(&url).expect("cookie header");
        let s = header.to_str().unwrap();
        assert!(s.contains("teldrive_access=new_acc"));
        assert!(s.contains("teldrive_refresh=new_ref"));

        let _ = std::fs::remove_file(tmp);
    }

    #[cfg(feature = "tanstack")]
    #[test]
    fn generated_infinite_queries_support_cursor_roundtrip() {
        use gpui_tanstack::OpenApiInfiniteQuery as _;

        let files = ops::ListFiles::default();
        let page2 = files.with_cursor(Some("abc123".to_string()));
        assert_eq!(page2.cursor.as_ref().map(|c| c.as_str()), Some("abc123"));
        assert!(page2.with_cursor(None).cursor.is_none());

        let jobs = ops::ListJobs::default();
        let jobs_p2 = jobs.with_cursor(Some("job-cursor-2".to_string()));
        assert_eq!(
            jobs_p2.cursor.as_ref().map(|c| c.as_str()),
            Some("job-cursor-2")
        );
    }
}
