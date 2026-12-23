// SPDX-License-Identifier: Apache-2.0
//! GitHub integration: OAuth device-flow sign-in, OS-keychain token storage
//! and a REST client with pagination, ETag caching and rate-limit awareness.
//!
//! No client secret or shared token is embedded. The OAuth App *client ID*
//! (which is public by design) is supplied at build time through
//! `GITDROP_GITHUB_CLIENT_ID` or configured by the user at runtime.

pub mod auth;
pub mod types;

pub use types::*;

use reqwest::header::{
    HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, ETAG, IF_NONE_MATCH, LINK, USER_AGENT,
};
use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub const API: &str = "https://api.github.com";
pub const WEB: &str = "https://github.com";

#[derive(Debug, thiserror::Error)]
pub enum GhError {
    #[error("not signed in to GitHub")]
    NotSignedIn,
    #[error("GitHub rejected the credentials (401). Sign in again.")]
    Unauthorized,
    #[error("GitHub API rate limit reached; resets at unix time {reset}")]
    RateLimited { reset: i64 },
    #[error("permission denied (403): {0}")]
    Forbidden(String),
    #[error("not found (404): {0}")]
    NotFound(String),
    #[error("GitHub rejected the request (422): {0}")]
    Validation(String),
    #[error("GitHub API error {status}: {message}")]
    Api { status: u16, message: String },
    #[error("network error: {0}")]
    Network(String),
    #[error("{0}")]
    Other(String),
}

impl Serialize for GhError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&gitdrop_security_redact(&self.to_string()))
    }
}

fn gitdrop_security_redact(s: &str) -> String {
    // Tokens are never put into error strings, but be defensive.
    let mut out = s.to_string();
    for prefix in ["ghp_", "gho_", "ghu_", "ghs_", "github_pat_"] {
        while let Some(i) = out.find(prefix) {
            let end = out[i..]
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .map(|e| i + e)
                .unwrap_or(out.len());
            out.replace_range(i..end, "[REDACTED]");
        }
    }
    out
}

impl From<reqwest::Error> for GhError {
    fn from(e: reqwest::Error) -> Self {
        GhError::Network(e.without_url().to_string())
    }
}

pub type Result<T> = std::result::Result<T, GhError>;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RateLimit {
    pub limit: Option<i64>,
    pub remaining: Option<i64>,
    pub reset: Option<i64>,
}

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    api: String,
    token: Option<String>,
    rate: Arc<Mutex<RateLimit>>,
    cache: Arc<Mutex<HashMap<String, (String, String)>>>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("api", &self.api)
            .field("token", &self.token.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

#[derive(serde::Deserialize)]
struct ApiErrorBody {
    message: Option<String>,
    errors: Option<Vec<serde_json::Value>>,
}

pub fn user_agent() -> String {
    format!(
        "GitDrop/{} (+https://tools.foulfoxhacks.dev/gitdrop)",
        env!("CARGO_PKG_VERSION")
    )
}

impl Client {
    pub fn new(token: Option<String>) -> Self {
        Self::with_base(API, token)
    }

    /// Construct against a custom base URL (tests, GitHub Enterprise).
    pub fn with_base(api: &str, token: Option<String>) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(user_agent())
            .timeout(std::time::Duration::from_secs(30))
            .connect_timeout(std::time::Duration::from_secs(10))
            .build()
            .expect("http client");
        Self {
            http,
            api: api.trim_end_matches('/').to_string(),
            token: token.filter(|t| !t.is_empty()),
            rate: Arc::new(Mutex::new(RateLimit::default())),
            cache: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn has_token(&self) -> bool {
        self.token.is_some()
    }

    pub fn rate_limit(&self) -> RateLimit {
        self.rate.lock().map(|r| r.clone()).unwrap_or_default()
    }

    fn url(&self, path: &str) -> String {
        if path.starts_with("http") {
            path.to_string()
        } else {
            format!("{}{}", self.api, path)
        }
    }

    fn headers(&self) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(
            ACCEPT,
            HeaderValue::from_static("application/vnd.github+json"),
        );
        h.insert(
            "X-GitHub-Api-Version",
            HeaderValue::from_static("2022-11-28"),
        );
        h.insert(USER_AGENT, HeaderValue::from_str(&user_agent()).unwrap());
        if let Some(t) = &self.token {
            if let Ok(mut v) = HeaderValue::from_str(&format!("Bearer {t}")) {
                v.set_sensitive(true);
                h.insert(AUTHORIZATION, v);
            }
        }
        h
    }

    fn record_rate(&self, h: &HeaderMap) {
        let get = |k: &str| {
            h.get(k)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<i64>().ok())
        };
        if let Ok(mut r) = self.rate.lock() {
            if let Some(v) = get("x-ratelimit-limit") {
                r.limit = Some(v);
            }
            if let Some(v) = get("x-ratelimit-remaining") {
                r.remaining = Some(v);
            }
            if let Some(v) = get("x-ratelimit-reset") {
                r.reset = Some(v);
            }
        }
    }

    async fn map_error(&self, status: StatusCode, headers: &HeaderMap, body: String) -> GhError {
        let parsed: Option<ApiErrorBody> = serde_json::from_str(&body).ok();
        let mut msg = parsed
            .as_ref()
            .and_then(|b| b.message.clone())
            .unwrap_or_else(|| body.chars().take(300).collect());
        if let Some(errs) = parsed.and_then(|b| b.errors) {
            let details: Vec<String> = errs
                .iter()
                .map(|e| {
                    e.get("message")
                        .and_then(|m| m.as_str())
                        .map(String::from)
                        .unwrap_or_else(|| e.to_string())
                })
                .collect();
            if !details.is_empty() {
                msg = format!("{msg}: {}", details.join("; "));
            }
        }
        let remaining = headers
            .get("x-ratelimit-remaining")
            .and_then(|v| v.to_str().ok());
        match status.as_u16() {
            401 => GhError::Unauthorized,
            403 | 429 if remaining == Some("0") || msg.to_lowercase().contains("rate limit") => {
                GhError::RateLimited {
                    reset: headers
                        .get("x-ratelimit-reset")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0),
                }
            }
            403 => GhError::Forbidden(msg),
            404 => GhError::NotFound(msg),
            422 => GhError::Validation(msg),
            s => GhError::Api {
                status: s,
                message: msg,
            },
        }
    }

    /// Send a request and return (status, headers, body text). Uses ETag
    /// caching for GETs (304 responses don't count against the rate limit).
    async fn send(
        &self,
        method: Method,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<(StatusCode, HeaderMap, String)> {
        let url = self.url(path);
        let mut req = self
            .http
            .request(method.clone(), &url)
            .headers(self.headers());
        let cacheable = method == Method::GET;
        if cacheable {
            if let Some((etag, _)) = self.cache.lock().ok().and_then(|c| c.get(&url).cloned()) {
                req = req.header(IF_NONE_MATCH, etag);
            }
        }
        if let Some(b) = body {
            req = req.json(b);
        }
        let resp = req.send().await?;
        let status = resp.status();
        let headers = resp.headers().clone();
        self.record_rate(&headers);
        if status == StatusCode::NOT_MODIFIED {
            if let Some((_, cached)) = self.cache.lock().ok().and_then(|c| c.get(&url).cloned()) {
                return Ok((StatusCode::OK, headers, cached));
            }
        }
        let text = resp.text().await?;
        if !status.is_success() {
            return Err(self.map_error(status, &headers, text).await);
        }
        if cacheable {
            if let Some(etag) = headers.get(ETAG).and_then(|v| v.to_str().ok()) {
                if let Ok(mut c) = self.cache.lock() {
                    if c.len() > 500 {
                        c.clear();
                    }
                    c.insert(url, (etag.to_string(), text.clone()));
                }
            }
        }
        Ok((status, headers, text))
    }

    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let (_, _, body) = self.send(Method::GET, path, None).await?;
        serde_json::from_str(&body)
            .map_err(|e| GhError::Other(format!("unexpected response from GitHub: {e}")))
    }

    async fn post<T: DeserializeOwned>(&self, path: &str, body: &serde_json::Value) -> Result<T> {
        let (_, _, text) = self.send(Method::POST, path, Some(body)).await?;
        if text.trim().is_empty() {
            return serde_json::from_str("null").map_err(|e| GhError::Other(e.to_string()));
        }
        serde_json::from_str(&text)
            .map_err(|e| GhError::Other(format!("unexpected response from GitHub: {e}")))
    }

    async fn post_empty(&self, path: &str, body: &serde_json::Value) -> Result<()> {
        self.send(Method::POST, path, Some(body)).await.map(|_| ())
    }

    /// GET all pages (follows `Link: rel="next"`), up to `max_pages`.
    pub async fn get_paged<T: DeserializeOwned>(
        &self,
        path: &str,
        max_pages: usize,
    ) -> Result<Vec<T>> {
        let mut out = Vec::new();
        let mut next = Some(path.to_string());
        let mut pages = 0;
        while let Some(p) = next.take() {
            let (_, headers, body) = self.send(Method::GET, &p, None).await?;
            let mut items: Vec<T> = serde_json::from_str(&body)
                .map_err(|e| GhError::Other(format!("unexpected response from GitHub: {e}")))?;
            out.append(&mut items);
            pages += 1;
            if pages >= max_pages {
                break;
            }
            next = headers
                .get(LINK)
                .and_then(|v| v.to_str().ok())
                .and_then(parse_next_link);
        }
        Ok(out)
    }

    fn require_token(&self) -> Result<()> {
        if self.token.is_none() {
            return Err(GhError::NotSignedIn);
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // Users & repositories
    // ------------------------------------------------------------------

    pub async fn user(&self) -> Result<User> {
        self.require_token()?;
        self.get("/user").await
    }

    /// Repositories the user owns or collaborates on.
    pub async fn my_repos(&self, max_pages: usize) -> Result<Vec<Repo>> {
        self.require_token()?;
        self.get_paged("/user/repos?per_page=100&sort=updated&affiliation=owner,collaborator,organization_member", max_pages).await
    }

    pub async fn search_repos(&self, query: &str) -> Result<Vec<Repo>> {
        #[derive(serde::Deserialize)]
        struct S {
            items: Vec<Repo>,
        }
        let q = urlencode(query);
        let s: S = self
            .get(&format!("/search/repositories?q={q}&per_page=50"))
            .await?;
        Ok(s.items)
    }

    pub async fn repo(&self, owner: &str, name: &str) -> Result<Repo> {
        self.get(&format!("/repos/{}/{}", seg(owner)?, seg(name)?))
            .await
    }

    /// Return the repository if it exists, `None` on 404.
    pub async fn find_repo(&self, owner: &str, name: &str) -> Result<Option<Repo>> {
        match self.repo(owner, name).await {
            Ok(r) => Ok(Some(r)),
            Err(GhError::NotFound(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub async fn create_repo(&self, req: &CreateRepo) -> Result<Repo> {
        self.require_token()?;
        validate_repo_name(&req.name)?;
        let body = serde_json::json!({
            "name": req.name,
            "description": req.description,
            "private": req.private,
            "auto_init": false,
            "has_issues": true,
        });
        match &req.org {
            Some(org) => {
                self.post(&format!("/orgs/{}/repos", seg(org)?), &body)
                    .await
            }
            None => self.post("/user/repos", &body).await,
        }
    }

    /// Idempotent create: returns the existing repository if it is already
    /// there (e.g. after a partially failed publish) instead of failing or
    /// creating a duplicate.
    pub async fn ensure_repo(&self, owner: &str, req: &CreateRepo) -> Result<(Repo, bool)> {
        if let Some(r) = self.find_repo(owner, &req.name).await? {
            return Ok((r, true));
        }
        match self.create_repo(req).await {
            Ok(r) => Ok((r, false)),
            Err(GhError::Validation(m)) if m.contains("already exists") => {
                let r = self.repo(owner, &req.name).await?;
                Ok((r, true))
            }
            Err(e) => Err(e),
        }
    }

    pub async fn contents(
        &self,
        owner: &str,
        repo: &str,
        path: &str,
        git_ref: Option<&str>,
    ) -> Result<Vec<ContentItem>> {
        let path = path.trim_matches('/');
        let mut url = format!(
            "/repos/{}/{}/contents/{}",
            seg(owner)?,
            seg(repo)?,
            path.split('/').map(urlencode).collect::<Vec<_>>().join("/")
        );
        if let Some(r) = git_ref {
            url.push_str(&format!("?ref={}", urlencode(r)));
        }
        let (_, _, body) = self.send(Method::GET, &url, None).await?;
        let v: serde_json::Value =
            serde_json::from_str(&body).map_err(|e| GhError::Other(e.to_string()))?;
        if v.is_array() {
            serde_json::from_value(v).map_err(|e| GhError::Other(e.to_string()))
        } else {
            Ok(vec![
                serde_json::from_value(v).map_err(|e| GhError::Other(e.to_string()))?
            ])
        }
    }

    pub async fn issues(&self, owner: &str, repo: &str, state: &str) -> Result<Vec<Issue>> {
        let items: Vec<Issue> = self
            .get_paged(
                &format!(
                    "/repos/{}/{}/issues?state={}&per_page=50",
                    seg(owner)?,
                    seg(repo)?,
                    seg(state)?
                ),
                2,
            )
            .await?;
        Ok(items
            .into_iter()
            .filter(|i| i.pull_request.is_none())
            .collect())
    }

    pub async fn pulls(&self, owner: &str, repo: &str, state: &str) -> Result<Vec<PullRequest>> {
        self.get_paged(
            &format!(
                "/repos/{}/{}/pulls?state={}&per_page=50",
                seg(owner)?,
                seg(repo)?,
                seg(state)?
            ),
            2,
        )
        .await
    }

    pub async fn pull_reviews(&self, owner: &str, repo: &str, number: u64) -> Result<Vec<Review>> {
        self.get(&format!(
            "/repos/{}/{}/pulls/{number}/reviews",
            seg(owner)?,
            seg(repo)?
        ))
        .await
    }

    /// Branch protection summary. `Ok(None)` = not protected; a 403 means the
    /// user lacks admin rights to view it and is reported as an error.
    pub async fn branch_protection(
        &self,
        owner: &str,
        repo: &str,
        branch: &str,
    ) -> Result<Option<serde_json::Value>> {
        match self
            .get::<serde_json::Value>(&format!(
                "/repos/{}/{}/branches/{}/protection",
                seg(owner)?,
                seg(repo)?,
                urlencode(branch)
            ))
            .await
        {
            Ok(v) => Ok(Some(v)),
            Err(GhError::NotFound(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    // ------------------------------------------------------------------
    // Actions
    // ------------------------------------------------------------------

    pub async fn workflows(&self, owner: &str, repo: &str) -> Result<Vec<Workflow>> {
        #[derive(serde::Deserialize)]
        struct W {
            workflows: Vec<Workflow>,
        }
        let w: W = self
            .get(&format!(
                "/repos/{}/{}/actions/workflows?per_page=100",
                seg(owner)?,
                seg(repo)?
            ))
            .await?;
        Ok(w.workflows)
    }

    pub async fn runs(
        &self,
        owner: &str,
        repo: &str,
        branch: Option<&str>,
        per_page: u32,
    ) -> Result<Vec<WorkflowRun>> {
        #[derive(serde::Deserialize)]
        struct R {
            workflow_runs: Vec<WorkflowRun>,
        }
        let mut url = format!(
            "/repos/{}/{}/actions/runs?per_page={}",
            seg(owner)?,
            seg(repo)?,
            per_page.clamp(1, 100)
        );
        if let Some(b) = branch {
            url.push_str(&format!("&branch={}", urlencode(b)));
        }
        let r: R = self.get(&url).await?;
        Ok(r.workflow_runs)
    }

    pub async fn jobs(&self, owner: &str, repo: &str, run_id: u64) -> Result<Vec<Job>> {
        #[derive(serde::Deserialize)]
        struct J {
            jobs: Vec<Job>,
        }
        let j: J = self
            .get(&format!(
                "/repos/{}/{}/actions/runs/{run_id}/jobs?per_page=100",
                seg(owner)?,
                seg(repo)?
            ))
            .await?;
        Ok(j.jobs)
    }

    /// Plain-text log for a job (follows GitHub's redirect to blob storage).
    pub async fn job_log(&self, owner: &str, repo: &str, job_id: u64) -> Result<String> {
        self.require_token()?;
        let (_, _, body) = self
            .send(
                Method::GET,
                &format!(
                    "/repos/{}/{}/actions/jobs/{job_id}/logs",
                    seg(owner)?,
                    seg(repo)?
                ),
                None,
            )
            .await?;
        Ok(body)
    }

    pub async fn rerun(
        &self,
        owner: &str,
        repo: &str,
        run_id: u64,
        failed_only: bool,
    ) -> Result<()> {
        self.require_token()?;
        let path = if failed_only {
            "rerun-failed-jobs"
        } else {
            "rerun"
        };
        self.post_empty(
            &format!(
                "/repos/{}/{}/actions/runs/{run_id}/{path}",
                seg(owner)?,
                seg(repo)?
            ),
            &serde_json::json!({}),
        )
        .await
    }

    pub async fn cancel_run(&self, owner: &str, repo: &str, run_id: u64) -> Result<()> {
        self.require_token()?;
        self.post_empty(
            &format!(
                "/repos/{}/{}/actions/runs/{run_id}/cancel",
                seg(owner)?,
                seg(repo)?
            ),
            &serde_json::json!({}),
        )
        .await
    }

    pub async fn dispatch(
        &self,
        owner: &str,
        repo: &str,
        workflow_id: u64,
        git_ref: &str,
        inputs: serde_json::Value,
    ) -> Result<()> {
        self.require_token()?;
        self.post_empty(
            &format!(
                "/repos/{}/{}/actions/workflows/{workflow_id}/dispatches",
                seg(owner)?,
                seg(repo)?
            ),
            &serde_json::json!({ "ref": git_ref, "inputs": inputs }),
        )
        .await
    }

    pub async fn run_artifacts(
        &self,
        owner: &str,
        repo: &str,
        run_id: u64,
    ) -> Result<Vec<Artifact>> {
        #[derive(serde::Deserialize)]
        struct A {
            artifacts: Vec<Artifact>,
        }
        let a: A = self
            .get(&format!(
                "/repos/{}/{}/actions/runs/{run_id}/artifacts",
                seg(owner)?,
                seg(repo)?
            ))
            .await?;
        Ok(a.artifacts)
    }

    // ------------------------------------------------------------------
    // Releases
    // ------------------------------------------------------------------

    pub async fn releases(&self, owner: &str, repo: &str) -> Result<Vec<Release>> {
        self.get_paged(
            &format!("/repos/{}/{}/releases?per_page=30", seg(owner)?, seg(repo)?),
            1,
        )
        .await
    }

    pub async fn create_release(
        &self,
        owner: &str,
        repo: &str,
        req: &CreateRelease,
    ) -> Result<Release> {
        self.require_token()?;
        let body = serde_json::to_value(req).map_err(|e| GhError::Other(e.to_string()))?;
        self.post(
            &format!("/repos/{}/{}/releases", seg(owner)?, seg(repo)?),
            &body,
        )
        .await
    }

    /// Upload a release asset from disk.
    pub async fn upload_asset(
        &self,
        release: &Release,
        file: &std::path::Path,
    ) -> Result<ReleaseAsset> {
        self.require_token()?;
        let name = file
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| GhError::Other("invalid file name".into()))?;
        let base = release
            .upload_url
            .split('{')
            .next()
            .unwrap_or(&release.upload_url);
        let url = format!("{base}?name={}", urlencode(name));
        let bytes = tokio_read(file).await?;
        let mut headers = self.headers();
        headers.insert(
            reqwest::header::CONTENT_TYPE,
            HeaderValue::from_static("application/octet-stream"),
        );
        let resp = self
            .http
            .post(url)
            .headers(headers)
            .body(bytes)
            .send()
            .await?;
        let status = resp.status();
        let h = resp.headers().clone();
        let text = resp.text().await?;
        if !status.is_success() {
            return Err(self.map_error(status, &h, text).await);
        }
        serde_json::from_str(&text).map_err(|e| GhError::Other(e.to_string()))
    }
}

async fn tokio_read(p: &std::path::Path) -> Result<Vec<u8>> {
    let p = p.to_path_buf();
    std::thread::spawn(move || std::fs::read(p))
        .join()
        .map_err(|_| GhError::Other("read failed".into()))?
        .map_err(|e| GhError::Other(e.to_string()))
}

/// Validate a single URL path segment (owner, repo, state…).
fn seg(s: &str) -> Result<&str> {
    if s.is_empty()
        || s.len() > 100
        || !s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        || s == "."
        || s == ".."
    {
        return Err(GhError::Other(format!("invalid name: {s}")));
    }
    Ok(s)
}

pub fn validate_repo_name(name: &str) -> Result<()> {
    seg(name).map(|_| ())
}

/// Suggest a valid repository name from a folder name.
pub fn suggest_repo_name(folder: &str) -> String {
    let mut s: String = folder
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect();
    while s.contains("--") {
        s = s.replace("--", "-");
    }
    let s = s.trim_matches(|c| c == '-' || c == '.').to_string();
    if s.is_empty() {
        "my-project".into()
    } else {
        s.chars().take(100).collect()
    }
}

pub fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn parse_next_link(h: &str) -> Option<String> {
    h.split(',').find_map(|part| {
        let mut segs = part.split(';');
        let url = segs
            .next()?
            .trim()
            .trim_start_matches('<')
            .trim_end_matches('>');
        segs.any(|s| s.trim() == "rel=\"next\"")
            .then(|| url.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_header() {
        let h = r#"<https://api.github.com/user/repos?page=2>; rel="next", <https://api.github.com/user/repos?page=5>; rel="last""#;
        assert_eq!(
            parse_next_link(h).as_deref(),
            Some("https://api.github.com/user/repos?page=2")
        );
        assert_eq!(parse_next_link(r#"<x>; rel="prev""#), None);
    }

    #[test]
    fn names() {
        assert_eq!(suggest_repo_name("My Cool Project!"), "My-Cool-Project");
        assert_eq!(suggest_repo_name("***"), "my-project");
        assert!(validate_repo_name("ok-name_1.2").is_ok());
        assert!(validate_repo_name("../x").is_err());
        assert_eq!(urlencode("a b/c"), "a%20b%2Fc");
    }

    #[test]
    fn redacts_tokens_in_errors() {
        assert_eq!(
            gitdrop_security_redact("bad ghp_abc123XYZ here"),
            "bad [REDACTED] here"
        );
    }
}
