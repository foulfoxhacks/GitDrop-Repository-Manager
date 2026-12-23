// SPDX-License-Identifier: Apache-2.0
//! One-click publish: folder → (init) → scan → .gitignore/LFS → commit →
//! create GitHub repo (idempotent) → remote → push → verify.
//!
//! Every step is safe to re-run after a partial failure: an existing
//! repository is reused, an existing matching remote is kept, nothing is
//! force-pushed and detected secrets are excluded unless explicitly allowed.

use gitdrop_core::project::{self, LfsSuggestion, ProjectInfo};
use gitdrop_git::{Git, GitError};
use gitdrop_github::{suggest_repo_name, CreateRepo, GhError};
use gitdrop_security::Finding;
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishPlan {
    pub path: String,
    pub suggested_name: String,
    pub project: ProjectInfo,
    pub is_repo: bool,
    pub has_commits: bool,
    pub current_branch: Option<String>,
    pub remotes: Vec<gitdrop_git::Remote>,
    pub github_remote: Option<String>,
    /// Files that would be committed (relative paths), capped at 5000.
    pub files: Vec<String>,
    pub file_count: usize,
    pub total_bytes: u64,
    pub findings: Vec<Finding>,
    /// Paths suggested for exclusion (secrets / sensitive files).
    pub suggested_exclusions: Vec<String>,
    pub gitignore_suggestion: Option<String>,
    pub lfs: LfsSuggestion,
    pub lfs_installed: bool,
    pub identity_ok: bool,
    pub uncommitted: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishOptions {
    pub path: String,
    pub owner: String,
    pub name: String,
    pub description: Option<String>,
    pub private: bool,
    pub branch: String,
    /// Write this content to `.gitignore` if none exists.
    pub gitignore: Option<String>,
    /// Paths to add to `.gitignore` (and remove from the index if tracked).
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default)]
    pub lfs_patterns: Vec<String>,
    pub commit_message: String,
    /// Allow committing files with secret findings (default false).
    #[serde(default)]
    pub allow_secrets: bool,
    /// Create under an organization.
    pub org: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishResult {
    pub html_url: String,
    pub clone_url: String,
    pub branch: String,
    pub commit: String,
    pub repo_existed: bool,
    pub remote_name: String,
    pub verified: bool,
    pub log: Vec<String>,
}

#[derive(Debug)]
pub enum PublishError {
    Invalid(String),
    Secrets(Vec<Finding>),
    Git(GitError),
    GitHub(GhError),
}

impl std::error::Error for PublishError {}

impl std::fmt::Display for PublishError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(m) => write!(f, "{m}"),
            Self::Secrets(list) => {
                write!(
                    f,
                    "Publishing stopped: {} possible secret(s) would be committed: ",
                    list.len()
                )?;
                let names: Vec<String> = list
                    .iter()
                    .take(5)
                    .map(|x| format!("{}:{} ({})", x.path, x.line, x.description))
                    .collect();
                write!(f, "{}", names.join(", "))
            }
            Self::Git(e) => write!(f, "{e}"),
            Self::GitHub(e) => write!(f, "{e}"),
        }
    }
}

impl Serialize for PublishError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&gitdrop_security::redact(&self.to_string()))
    }
}

impl From<GitError> for PublishError {
    fn from(e: GitError) -> Self {
        Self::Git(e)
    }
}
impl From<GhError> for PublishError {
    fn from(e: GhError) -> Self {
        Self::GitHub(e)
    }
}

/// Analyse a folder for publishing. Read-only.
pub fn plan(path: &Path) -> Result<PublishPlan, PublishError> {
    if !path.is_dir() {
        return Err(PublishError::Invalid(format!(
            "not a folder: {}",
            path.display()
        )));
    }
    let info = project::detect(path);
    let git = Git::new(path);
    let is_repo = git.is_repo();
    let has_commits = is_repo && git.head_oid().is_some();
    let remotes = if is_repo {
        git.remotes().unwrap_or_default()
    } else {
        vec![]
    };
    let github_remote = remotes
        .iter()
        .find_map(|r| r.github_slug().map(|(o, n)| format!("{o}/{n}")));

    // Files that would be committed.
    let mut files: Vec<String> = Vec::new();
    if is_repo {
        files.extend(git.tracked_files().unwrap_or_default());
        files.extend(git.untracked_files().unwrap_or_default());
    } else {
        let gi = std::fs::read_to_string(path.join(".gitignore")).unwrap_or_default();
        let patterns: Vec<String> = gi
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(String::from)
            .collect();
        gitdrop_core::fsops::walk_files(path, true, |p, _| {
            let rel = p
                .strip_prefix(path)
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/");
            if !simple_ignored(&rel, &patterns) {
                files.push(rel);
            }
        });
    }
    files.sort();
    files.dedup();
    let mut findings = Vec::new();
    let mut total = 0u64;
    for f in &files {
        let p = path.join(f);
        if let Ok(m) = std::fs::metadata(&p) {
            total += m.len();
        }
        if findings.len() < 500 {
            findings.extend(gitdrop_security::scan_file(path, &p));
        }
    }
    let mut excl: Vec<String> = findings.iter().map(|f| f.path.clone()).collect();
    excl.sort();
    excl.dedup();
    let identity = git.identity();
    let uncommitted = if is_repo {
        git.status().map(|s| s.entries.len()).unwrap_or(0)
    } else {
        files.len()
    };
    Ok(PublishPlan {
        path: path.display().to_string(),
        suggested_name: suggest_repo_name(&crate::repo_name(path)),
        is_repo,
        has_commits,
        current_branch: if is_repo { git.current_branch() } else { None },
        remotes,
        github_remote,
        file_count: files.len(),
        files: files.into_iter().take(5000).collect(),
        total_bytes: total,
        findings,
        suggested_exclusions: excl,
        gitignore_suggestion: (!info.has_gitignore)
            .then(|| project::gitignore_template(&info.kinds)),
        lfs: project::lfs_suggestions(path, &info.kinds),
        lfs_installed: gitdrop_git::lfs_version().is_some(),
        identity_ok: identity.name.is_some() && identity.email.is_some(),
        uncommitted,
        project: info,
    })
}

/// Very small gitignore matcher used only for previews of not-yet-initialized
/// folders (after `git init`, Git itself is authoritative).
fn simple_ignored(rel: &str, patterns: &[String]) -> bool {
    let mut ignored = false;
    for p in patterns {
        let (neg, pat) = match p.strip_prefix('!') {
            Some(r) => (true, r),
            None => (false, p.as_str()),
        };
        let pat = pat.trim_start_matches('/');
        let dir = pat.trim_end_matches('/');
        let hit = rel.split('/').any(|seg| gitdrop_notify::glob(dir, seg))
            || gitdrop_notify::glob(pat, rel)
            || rel.starts_with(&format!("{dir}/"));
        if hit {
            ignored = !neg;
        }
    }
    ignored
}

pub type BoxFut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Creates or finds the remote repository. Implemented for the GitHub client
/// and for local bare repositories in tests.
pub trait RepoProvider: Send + Sync {
    /// Returns (clone_url, html_url, existed).
    fn ensure<'a>(
        &'a self,
        owner: &'a str,
        req: &'a CreateRepo,
    ) -> BoxFut<'a, Result<(String, String, bool), GhError>>;
    fn token(&self) -> Option<String>;
}

pub struct GitHubProvider(pub gitdrop_github::Client, pub Option<String>);

impl RepoProvider for GitHubProvider {
    fn ensure<'a>(
        &'a self,
        owner: &'a str,
        req: &'a CreateRepo,
    ) -> BoxFut<'a, Result<(String, String, bool), GhError>> {
        Box::pin(async move {
            let (r, existed) = self.0.ensure_repo(owner, req).await?;
            if existed && r.permissions.as_ref().map(|p| !p.push).unwrap_or(false) {
                return Err(GhError::Forbidden(format!(
                    "you do not have push access to {}",
                    r.full_name
                )));
            }
            Ok((r.clone_url, r.html_url, existed))
        })
    }
    fn token(&self) -> Option<String> {
        self.1.clone()
    }
}

/// Execute a publish. `progress(step, message)` is called as work proceeds.
pub async fn execute(
    opts: &PublishOptions,
    provider: &dyn RepoProvider,
    progress: &(dyn Fn(&str, &str) + Send + Sync),
) -> Result<PublishResult, PublishError> {
    let path = PathBuf::from(&opts.path);
    let mut log = Vec::new();
    let mut step = |s: &str, m: String| {
        progress(s, &m);
        log.push(format!("[{s}] {m}"));
    };
    gitdrop_github::validate_repo_name(&opts.name)?;
    gitdrop_git::validate_branch_name(&opts.branch)?;
    if opts.owner.trim().is_empty() {
        return Err(PublishError::Invalid("choose a GitHub account".into()));
    }
    if opts.commit_message.trim().is_empty() {
        return Err(PublishError::Invalid("commit message is required".into()));
    }
    let git = Git::new(&path).with_github_token(provider.token());

    // 1. Init
    if !git.is_repo() {
        git.init(&opts.branch)?;
        step(
            "init",
            format!("Initialized repository on '{}'", opts.branch),
        );
    }
    let id = git.identity();
    if id.name.is_none() || id.email.is_none() {
        return Err(PublishError::Invalid(
            "Git identity is not configured. Set your name and email first.".into(),
        ));
    }

    // 2. .gitignore + exclusions
    let gi_path = path.join(".gitignore");
    if let Some(content) = &opts.gitignore {
        if !gi_path.exists() {
            std::fs::write(&gi_path, content).map_err(|e| PublishError::Invalid(e.to_string()))?;
            step("gitignore", "Created .gitignore".into());
        }
    }
    if !opts.exclude.is_empty() {
        let mut existing = std::fs::read_to_string(&gi_path).unwrap_or_default();
        let mut added = Vec::new();
        for ex in &opts.exclude {
            if ex.contains("..") || ex.starts_with('/') {
                continue;
            }
            let line = format!("/{}", ex.trim_start_matches('/'));
            if !existing.lines().any(|l| l.trim() == line) {
                added.push(line);
            }
        }
        if !added.is_empty() {
            if !existing.is_empty() && !existing.ends_with('\n') {
                existing.push('\n');
            }
            existing.push_str("\n# Excluded by GitDrop (possible secrets)\n");
            existing.push_str(&added.join("\n"));
            existing.push('\n');
            std::fs::write(&gi_path, existing).map_err(|e| PublishError::Invalid(e.to_string()))?;
            step(
                "exclude",
                format!("Excluded {} sensitive path(s) via .gitignore", added.len()),
            );
        }
        let tracked = git.tracked_files().unwrap_or_default();
        let to_untrack: Vec<String> = opts
            .exclude
            .iter()
            .filter(|e| tracked.contains(e))
            .cloned()
            .collect();
        if !to_untrack.is_empty() {
            let mut args = vec![
                "rm".to_string(),
                "--cached".into(),
                "--quiet".into(),
                "--".into(),
            ];
            args.extend(to_untrack.iter().cloned());
            git.run(args)?;
            step(
                "exclude",
                format!(
                    "Stopped tracking {} file(s) (files kept on disk)",
                    to_untrack.len()
                ),
            );
        }
    }

    // 3. LFS
    if !opts.lfs_patterns.is_empty() {
        git.lfs_track(&opts.lfs_patterns)?;
        step(
            "lfs",
            format!("Tracking with Git LFS: {}", opts.lfs_patterns.join(", ")),
        );
    }

    // 4. Stage + final secret scan of what will be committed.
    git.stage_all()?;
    let staged: Vec<String> = git
        .run([
            "diff",
            "--cached",
            "--name-only",
            "--diff-filter=ACMR",
            "-z",
        ])?
        .stdout
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    let mut findings = Vec::new();
    for f in &staged {
        findings.extend(gitdrop_security::scan_file(&path, &path.join(f)));
    }
    if !findings.is_empty() && !opts.allow_secrets {
        let paths: Vec<String> = findings.iter().map(|f| f.path.clone()).collect();
        let _ = git.unstage(&paths);
        return Err(PublishError::Secrets(findings));
    }

    // 5. Commit if needed.
    let has_head = git.head_oid().is_some();
    if !staged.is_empty() || !has_head {
        if staged.is_empty() && !has_head {
            return Err(PublishError::Invalid("there are no files to commit".into()));
        }
        let sha = git.commit(&opts.commit_message, false)?;
        step("commit", format!("Created commit {}", &sha[..7]));
    } else {
        step(
            "commit",
            "Nothing new to commit; publishing existing history".into(),
        );
    }

    // Use the requested branch name for a fresh repository.
    let mut branch = git.current_branch().ok_or_else(|| {
        PublishError::Invalid("HEAD is detached; check out a branch first".into())
    })?;
    if !has_head && branch != opts.branch {
        git.run(["branch", "-m", &opts.branch])?;
        branch = opts.branch.clone();
    }

    // 6. Remote repository (idempotent).
    let req = CreateRepo {
        name: opts.name.clone(),
        description: opts.description.clone(),
        private: opts.private,
        org: opts.org.clone(),
    };
    let owner = opts.org.clone().unwrap_or_else(|| opts.owner.clone());
    let (clone_url, html_url, existed) = provider.ensure(&owner, &req).await?;
    step(
        "repo",
        if existed {
            format!("Using existing repository {html_url}")
        } else {
            format!("Created repository {html_url}")
        },
    );

    // 7. Remote config: reuse matching remote, else origin, else 'github'.
    let target_slug = gitdrop_git::github_slug(&clone_url);
    let remotes = git.remotes()?;
    let same = |u: &str| {
        u == clone_url || (target_slug.is_some() && gitdrop_git::github_slug(u) == target_slug)
    };
    let remote_name = if let Some(r) = remotes.iter().find(|r| same(&r.fetch_url)) {
        r.name.clone()
    } else if !remotes.iter().any(|r| r.name == "origin") {
        git.add_remote("origin", &clone_url)?;
        step("remote", "Added remote 'origin'".into());
        "origin".into()
    } else {
        let name = if remotes.iter().any(|r| r.name == "github") {
            "gitdrop"
        } else {
            "github"
        };
        git.add_remote(name, &clone_url)?;
        step(
            "remote",
            format!("'origin' points elsewhere; added remote '{name}'"),
        );
        name.into()
    };

    // 8. Push (never forced).
    git.push(&remote_name, &branch, true).map_err(|e| match e {
        GitError::Failed { stderr, .. } if stderr.contains("rejected") || stderr.contains("non-fast-forward") => PublishError::Invalid(
            "The remote branch has commits you don't have. Pull first (GitDrop never force-pushes), then publish again.".into(),
        ),
        other => PublishError::Git(other),
    })?;
    step("push", format!("Pushed '{branch}' to {remote_name}"));

    // 9. Verify.
    let head = git.head_oid().unwrap_or_default();
    let remote_sha = git.remote_branch_sha(&remote_name, &branch).unwrap_or(None);
    let verified = remote_sha.as_deref() == Some(head.as_str());
    step(
        "verify",
        if verified {
            "Remote branch matches local HEAD".into()
        } else {
            "Could not verify the remote branch".into()
        },
    );

    Ok(PublishResult {
        html_url,
        clone_url,
        branch,
        commit: head,
        repo_existed: existed,
        remote_name,
        verified,
        log,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct LocalProvider {
        bare: PathBuf,
        created: Mutex<u32>,
    }
    impl RepoProvider for LocalProvider {
        fn ensure<'a>(
            &'a self,
            _o: &'a str,
            _r: &'a CreateRepo,
        ) -> BoxFut<'a, Result<(String, String, bool), GhError>> {
            Box::pin(async move {
                let existed = self.bare.exists();
                if !existed {
                    std::fs::create_dir_all(&self.bare).unwrap();
                    Git::new(&self.bare)
                        .run(["init", "--bare", "-b", "main"])
                        .unwrap();
                    *self.created.lock().unwrap() += 1;
                }
                let url = self.bare.to_string_lossy().replace('\\', "/");
                Ok((url.clone(), url, existed))
            })
        }
        fn token(&self) -> Option<String> {
            None
        }
    }

    fn opts(path: &Path) -> PublishOptions {
        PublishOptions {
            path: path.display().to_string(),
            owner: "me".into(),
            name: "proj".into(),
            description: None,
            private: true,
            branch: "main".into(),
            gitignore: Some("node_modules/\n".into()),
            exclude: vec![],
            lfs_patterns: vec![],
            commit_message: "Initial commit".into(),
            allow_secrets: false,
            org: None,
        }
    }

    fn identity(path: &Path) {
        let g = Git::new(path);
        g.init("main").unwrap();
        g.set_identity("T", "t@example.com", false).unwrap();
        g.run(["config", "commit.gpgsign", "false"]).unwrap();
    }

    #[tokio::test]
    async fn publish_end_to_end_and_repeat() {
        let root = tempfile::tempdir().unwrap();
        let proj = root.path().join("proj");
        std::fs::create_dir(&proj).unwrap();
        std::fs::write(proj.join("main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(
            proj.join(".env"),
            "TOKEN=ghp_abcdefghijklmnopqrstuvwxyz0123456789AB\n",
        )
        .unwrap();
        identity(&proj);

        let p = plan(&proj).unwrap();
        assert!(p.suggested_exclusions.contains(&".env".to_string()));
        assert!(p.gitignore_suggestion.is_some());

        let provider = LocalProvider {
            bare: root.path().join("remote.git"),
            created: Mutex::new(0),
        };
        // Without excluding the secret, publish refuses.
        let err = execute(&opts(&proj), &provider, &|_, _| {})
            .await
            .unwrap_err();
        assert!(matches!(err, PublishError::Secrets(_)), "{err}");

        let mut o = opts(&proj);
        o.exclude = p.suggested_exclusions.clone();
        let r = execute(&o, &provider, &|_, _| {}).await.unwrap();
        assert!(r.verified, "{:?}", r.log);
        assert_eq!(r.branch, "main");
        assert!(!r.repo_existed);
        assert!(!Git::new(&proj)
            .tracked_files()
            .unwrap()
            .contains(&".env".to_string()));

        // Repeat publish after new commit: reuses repo and remote, no duplicate.
        std::fs::write(proj.join("lib.rs"), "pub fn x() {}\n").unwrap();
        o.commit_message = "Add lib".into();
        let r2 = execute(&o, &provider, &|_, _| {}).await.unwrap();
        assert!(r2.repo_existed && r2.verified);
        assert_eq!(*provider.created.lock().unwrap(), 1);
        assert_eq!(r2.remote_name, "origin");
    }

    #[test]
    fn simple_ignore_matcher() {
        let pats = vec![
            "node_modules/".to_string(),
            "*.log".into(),
            "!keep.log".into(),
        ];
        assert!(simple_ignored("node_modules/a/b.js", &pats));
        assert!(simple_ignored("x/debug.log", &pats));
        assert!(!simple_ignored("keep.log", &pats));
        assert!(!simple_ignored("src/main.rs", &pats));
    }
}
