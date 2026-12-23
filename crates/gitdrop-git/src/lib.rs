// SPDX-License-Identifier: Apache-2.0
//! Git engine for GitDrop.
//!
//! All operations shell out to the `git` CLI with **separated arguments**
//! (never a shell string), `GIT_TERMINAL_PROMPT=0` so nothing blocks on an
//! invisible prompt, and machine-readable output formats.
//!
//! Safety rules enforced here (and therefore in both the GUI and the CLI):
//! * no force-push, no hard reset, no history rewriting APIs exist;
//! * branch deletion uses `-d` (merged only) unless `force` is passed by an
//!   explicit, confirmed caller;
//! * pull defaults to `--ff-only`.

pub mod health;
pub mod parse;

pub use parse::*;

use serde::Serialize;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("Git is not installed or not on PATH")]
    NotInstalled,
    #[error("not a Git repository: {0}")]
    NotARepo(String),
    #[error("invalid {kind}: {value}")]
    Invalid { kind: &'static str, value: String },
    #[error("git {command} failed (exit {code}): {stderr}")]
    Failed {
        command: String,
        code: i32,
        stderr: String,
    },
    #[error("{0}")]
    Refused(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl Serialize for GitError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&gitdrop_security::redact(&self.to_string()))
    }
}

pub type Result<T> = std::result::Result<T, GitError>;

/// Raw command result, with secrets already redacted from the text.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CmdOutput {
    pub command: String,
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Clone)]
pub struct Git {
    dir: PathBuf,
    token: Option<String>,
}

fn base_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .env("GIT_PAGER", "cat")
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// `git --version`, or `None` if Git is not available.
pub fn git_version() -> Option<String> {
    let out = base_command("git").arg("--version").output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// `git lfs version`, or `None`.
pub fn lfs_version() -> Option<String> {
    let out = base_command("git").args(["lfs", "version"]).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Validate a branch name with `git check-ref-format --branch`.
pub fn validate_branch_name(name: &str) -> Result<()> {
    if name.is_empty() || name.starts_with('-') || name.len() > 200 {
        return Err(GitError::Invalid {
            kind: "branch name",
            value: name.into(),
        });
    }
    let out = base_command("git")
        .args(["check-ref-format", "--branch", name])
        .output()?;
    if out.status.success() {
        Ok(())
    } else {
        Err(GitError::Invalid {
            kind: "branch name",
            value: name.into(),
        })
    }
}

fn validate_tag_name(name: &str) -> Result<()> {
    if name.is_empty() || name.starts_with('-') {
        return Err(GitError::Invalid {
            kind: "tag name",
            value: name.into(),
        });
    }
    let out = base_command("git")
        .args(["check-ref-format", &format!("refs/tags/{name}")])
        .output()?;
    if out.status.success() {
        Ok(())
    } else {
        Err(GitError::Invalid {
            kind: "tag name",
            value: name.into(),
        })
    }
}

fn validate_remote_name(name: &str) -> Result<()> {
    let ok = !name.is_empty()
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    if ok {
        Ok(())
    } else {
        Err(GitError::Invalid {
            kind: "remote name",
            value: name.into(),
        })
    }
}

fn validate_url(url: &str) -> Result<()> {
    let ok = !url.starts_with('-')
        && !url.contains(char::is_whitespace)
        && (url.starts_with("https://")
            || url.starts_with("http://")
            || url.starts_with("ssh://")
            || url.starts_with("git@")
            || url.starts_with("file://")
            || Path::new(url).is_absolute());
    // Refuse transport helpers that can execute commands (`ext::`, `fd::`).
    if ok && !url.contains("::") {
        Ok(())
    } else {
        Err(GitError::Invalid {
            kind: "remote URL",
            value: gitdrop_security::redact(url),
        })
    }
}

/// Paths are passed after `--` so they are never parsed as options.
fn pathspecs(paths: &[String]) -> impl Iterator<Item = &str> {
    std::iter::once("--").chain(paths.iter().map(|s| s.as_str()))
}

impl Git {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            token: None,
        }
    }

    /// Attach a GitHub token for HTTPS remotes on github.com. It is passed to
    /// Git through environment config (not argv), so it does not appear in the
    /// process list or in command output.
    pub fn with_github_token(mut self, token: Option<String>) -> Self {
        self.token = token.filter(|t| !t.is_empty());
        self
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn command<I, S>(&self, args: I) -> Command
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut cmd = base_command("git");
        cmd.arg("-C").arg(&self.dir);
        if let Some(t) = &self.token {
            use base64_lite::encode;
            let header = format!(
                "AUTHORIZATION: basic {}",
                encode(format!("x-access-token:{t}").as_bytes())
            );
            cmd.env("GIT_CONFIG_COUNT", "1")
                .env("GIT_CONFIG_KEY_0", "http.https://github.com/.extraheader")
                .env("GIT_CONFIG_VALUE_0", header);
        }
        cmd.args(args);
        cmd
    }

    /// Run git and return output; non-zero exit is an error.
    pub fn run<I, S>(&self, args: I) -> Result<CmdOutput>
    where
        I: IntoIterator<Item = S> + Clone,
        S: AsRef<OsStr>,
    {
        let out = self.run_unchecked(args)?;
        if out.code != 0 {
            return Err(GitError::Failed {
                command: out.command,
                code: out.code,
                stderr: out.stderr.trim().to_string(),
            });
        }
        Ok(out)
    }

    /// Run git and return output regardless of exit code.
    pub fn run_unchecked<I, S>(&self, args: I) -> Result<CmdOutput>
    where
        I: IntoIterator<Item = S> + Clone,
        S: AsRef<OsStr>,
    {
        let display: Vec<String> = args
            .clone()
            .into_iter()
            .map(|a| a.as_ref().to_string_lossy().into_owned())
            .collect();
        let out = self.command(args).output().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                GitError::NotInstalled
            } else {
                GitError::Io(e)
            }
        })?;
        Ok(CmdOutput {
            command: gitdrop_security::redact(&format!("git {}", display.join(" "))),
            code: out.status.code().unwrap_or(-1),
            stdout: gitdrop_security::redact(&String::from_utf8_lossy(&out.stdout)),
            stderr: gitdrop_security::redact(&String::from_utf8_lossy(&out.stderr)),
        })
    }

    /// Raw stdout without redaction (for parsing structured output such as
    /// `-z` status, where redaction could corrupt the format).
    fn raw<I, S>(&self, args: I) -> Result<String>
    where
        I: IntoIterator<Item = S> + Clone,
        S: AsRef<OsStr>,
    {
        let display: Vec<String> = args
            .clone()
            .into_iter()
            .map(|a| a.as_ref().to_string_lossy().into_owned())
            .collect();
        let out = self.command(args).output().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                GitError::NotInstalled
            } else {
                GitError::Io(e)
            }
        })?;
        if !out.status.success() {
            return Err(GitError::Failed {
                command: format!("git {}", display.join(" ")),
                code: out.status.code().unwrap_or(-1),
                stderr: gitdrop_security::redact(String::from_utf8_lossy(&out.stderr).trim()),
            });
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    // ------------------------------------------------------------------
    // Repository
    // ------------------------------------------------------------------

    /// Return the repository top-level directory, or `None` if `dir` is not
    /// inside a work tree.
    pub fn toplevel(&self) -> Option<PathBuf> {
        let s = self.raw(["rev-parse", "--show-toplevel"]).ok()?;
        let p = PathBuf::from(s.trim());
        Some(gitdrop_core::paths::canonical(&p).unwrap_or(p))
    }

    pub fn is_repo(&self) -> bool {
        self.raw(["rev-parse", "--is-inside-work-tree"])
            .map(|s| s.trim() == "true")
            .unwrap_or(false)
    }

    pub fn init(&self, default_branch: &str) -> Result<CmdOutput> {
        validate_branch_name(default_branch)?;
        std::fs::create_dir_all(&self.dir)?;
        self.run(["init", "-b", default_branch])
    }

    /// Clone `url` into `dest` (which must not exist or be empty).
    pub fn clone_repo(url: &str, dest: &Path, token: Option<String>) -> Result<CmdOutput> {
        validate_url(url)?;
        if dest.exists() && std::fs::read_dir(dest)?.next().is_some() {
            return Err(GitError::Refused(format!(
                "destination is not empty: {}",
                dest.display()
            )));
        }
        let parent = dest
            .parent()
            .ok_or_else(|| GitError::Refused("invalid destination".into()))?;
        std::fs::create_dir_all(parent)?;
        let g = Git::new(parent).with_github_token(token);
        g.run([
            "clone".as_ref(),
            "--progress".as_ref(),
            "--".as_ref(),
            OsStr::new(url),
            dest.as_os_str(),
        ])
    }

    pub fn config_get(&self, key: &str, global: bool) -> Option<String> {
        let args: Vec<&str> = if global {
            vec!["config", "--global", "--get", key]
        } else {
            vec!["config", "--get", key]
        };
        self.raw(args)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    pub fn identity(&self) -> Identity {
        Identity {
            name: self.config_get("user.name", false),
            email: self.config_get("user.email", false),
            global_name: self.config_get("user.name", true),
            global_email: self.config_get("user.email", true),
        }
    }

    pub fn set_identity(&self, name: &str, email: &str, global: bool) -> Result<()> {
        if name.trim().is_empty() || !email.contains('@') {
            return Err(GitError::Invalid {
                kind: "identity",
                value: format!("{name} <{email}>"),
            });
        }
        let scope = if global { "--global" } else { "--local" };
        self.run(["config", scope, "user.name", name.trim()])?;
        self.run(["config", scope, "user.email", email.trim()])?;
        Ok(())
    }

    // ------------------------------------------------------------------
    // Status, staging, commits
    // ------------------------------------------------------------------

    pub fn status(&self) -> Result<RepoStatus> {
        if !self.is_repo() {
            return Err(GitError::NotARepo(self.dir.display().to_string()));
        }
        let raw = self.raw([
            "--no-optional-locks",
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=all",
        ])?;
        let mut st = parse_status_v2(&raw);
        let gitdir = self
            .raw(["rev-parse", "--absolute-git-dir"])
            .map(|s| PathBuf::from(s.trim()))
            .ok();
        if let Some(gd) = gitdir {
            st.merging = gd.join("MERGE_HEAD").exists();
            st.rebasing = gd.join("rebase-merge").exists() || gd.join("rebase-apply").exists();
            st.cherry_picking = gd.join("CHERRY_PICK_HEAD").exists();
        }
        st.stash_count = self
            .raw(["stash", "list"])
            .map(|s| s.lines().count())
            .unwrap_or(0);
        Ok(st)
    }

    pub fn stage(&self, paths: &[String]) -> Result<CmdOutput> {
        let mut args = vec!["add"];
        args.extend(pathspecs(paths));
        self.run(args)
    }

    pub fn stage_all(&self) -> Result<CmdOutput> {
        self.run(["add", "--all"])
    }

    pub fn unstage(&self, paths: &[String]) -> Result<CmdOutput> {
        if self.head_oid().is_none() {
            let mut args = vec!["rm", "--cached", "-r", "--quiet"];
            args.extend(pathspecs(paths));
            return self.run(args);
        }
        let mut args = vec!["restore", "--staged"];
        args.extend(pathspecs(paths));
        self.run(args)
    }

    /// Discard unstaged changes to tracked files. **Destructive**; callers
    /// must have shown a preview and obtained confirmation.
    pub fn discard(&self, paths: &[String]) -> Result<CmdOutput> {
        if paths.is_empty() {
            return Err(GitError::Refused("no paths given".into()));
        }
        let mut args = vec!["restore", "--worktree"];
        args.extend(pathspecs(paths));
        self.run(args)
    }

    pub fn head_oid(&self) -> Option<String> {
        self.raw(["rev-parse", "--verify", "--quiet", "HEAD"])
            .ok()
            .map(|s| s.trim().to_string())
    }

    pub fn current_branch(&self) -> Option<String> {
        self.raw(["symbolic-ref", "--quiet", "--short", "HEAD"])
            .ok()
            .map(|s| s.trim().to_string())
    }

    /// Create a commit from the index. Returns the new commit SHA.
    pub fn commit(&self, message: &str, allow_empty: bool) -> Result<String> {
        if message.trim().is_empty() {
            return Err(GitError::Invalid {
                kind: "commit message",
                value: "(empty)".into(),
            });
        }
        let mut args = vec!["commit", "--quiet", "-m", message];
        if allow_empty {
            args.push("--allow-empty");
        }
        self.run(args)?;
        self.head_oid()
            .ok_or_else(|| GitError::Refused("commit did not produce HEAD".into()))
    }

    /// Unified diff for one file (`staged` = index vs HEAD).
    pub fn diff_file(&self, path: &str, staged: bool) -> Result<String> {
        let mut args = vec!["diff", "--no-color", "--no-ext-diff"];
        if staged {
            args.push("--cached");
        }
        args.extend(["--", path]);
        let out = self.raw(args)?;
        if out.is_empty() && !staged {
            // Untracked file: synthesize an "all added" diff.
            let p = self.dir.join(path);
            if let Ok(bytes) = std::fs::read(&p) {
                if bytes.iter().take(8000).any(|b| *b == 0) {
                    return Ok(format!("Binary file {path} (untracked)\n"));
                }
                let text = String::from_utf8_lossy(&bytes);
                let n = text.lines().count();
                let mut s = format!("diff --git a/{path} b/{path}\nnew file\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,{n} @@\n");
                for l in text.lines() {
                    s.push('+');
                    s.push_str(l);
                    s.push('\n');
                }
                return Ok(s);
            }
        }
        Ok(out)
    }

    pub fn log(
        &self,
        limit: usize,
        skip: usize,
        rev: Option<&str>,
        path: Option<&str>,
    ) -> Result<Vec<Commit>> {
        if self.head_oid().is_none() && rev.is_none() {
            return Ok(vec![]);
        }
        let limit = format!("--max-count={}", limit.clamp(1, 5000));
        let skip = format!("--skip={skip}");
        let mut args = vec!["log", "--date-order", &limit, &skip, LOG_FORMAT];
        let rev = rev.unwrap_or("HEAD");
        if rev == "--all" {
            args.push("--all");
        } else {
            if rev.starts_with('-') {
                return Err(GitError::Invalid {
                    kind: "revision",
                    value: rev.into(),
                });
            }
            args.push(rev);
        }
        if let Some(p) = path {
            args.extend(["--", p]);
        }
        Ok(parse_log(&self.raw(args)?))
    }

    pub fn show(&self, sha: &str) -> Result<CommitDetail> {
        if !sha.chars().all(|c| c.is_ascii_hexdigit()) || sha.len() < 4 {
            return Err(GitError::Invalid {
                kind: "commit",
                value: sha.into(),
            });
        }
        let mut commits = parse_log(&self.raw(["log", "-1", LOG_FORMAT, sha])?);
        let commit = commits.pop().ok_or_else(|| GitError::Invalid {
            kind: "commit",
            value: sha.into(),
        })?;
        let body = self
            .raw(["log", "-1", "--format=%b", sha])?
            .trim()
            .to_string();
        let files = parse_name_status(&self.raw([
            "show",
            "--format=",
            "--name-status",
            "-z",
            "--no-renames",
            sha,
        ])?);
        let stat = self
            .raw(["show", "--format=", "--shortstat", sha])?
            .trim()
            .to_string();
        Ok(CommitDetail {
            commit,
            body,
            files,
            stat,
        })
    }

    pub fn show_file_diff(&self, sha: &str, path: &str) -> Result<String> {
        if !sha.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(GitError::Invalid {
                kind: "commit",
                value: sha.into(),
            });
        }
        self.raw(["show", "--no-color", "--format=", sha, "--", path])
    }

    // ------------------------------------------------------------------
    // Branches
    // ------------------------------------------------------------------

    pub fn branches(&self) -> Result<Vec<Branch>> {
        let raw = self.raw([
            "for-each-ref",
            "--format=%(HEAD)%1f%(refname)%1f%(refname:short)%1f%(objectname)%1f%(upstream:short)%1f%(upstream:track)%1f%(committerdate:unix)%1f%(contents:subject)",
            "refs/heads",
            "refs/remotes",
        ])?;
        Ok(parse_branches(&raw))
    }

    pub fn create_branch(
        &self,
        name: &str,
        start: Option<&str>,
        checkout: bool,
    ) -> Result<CmdOutput> {
        validate_branch_name(name)?;
        let mut args = if checkout {
            vec!["switch", "-c", name]
        } else {
            vec!["branch", name]
        };
        if let Some(s) = start {
            if s.starts_with('-') {
                return Err(GitError::Invalid {
                    kind: "start point",
                    value: s.into(),
                });
            }
            args.push(s);
        }
        self.run(args)
    }

    /// Switch branches. Git itself refuses if local changes would be lost.
    pub fn checkout(&self, name: &str) -> Result<CmdOutput> {
        if name.starts_with('-') {
            return Err(GitError::Invalid {
                kind: "branch",
                value: name.into(),
            });
        }
        // `origin/feature` -> create tracking branch `feature`.
        if let Some(local) = name.split_once('/').map(|(_, b)| b) {
            if self.branches()?.iter().any(|b| b.remote && b.name == name)
                && !self
                    .branches()?
                    .iter()
                    .any(|b| !b.remote && b.name == local)
            {
                return self.run(["switch", "--track", name]);
            }
        }
        self.run(["switch", name])
    }

    /// Delete a local branch. Without `force`, Git refuses unmerged branches.
    pub fn delete_branch(&self, name: &str, force: bool) -> Result<CmdOutput> {
        validate_branch_name(name)?;
        if self.current_branch().as_deref() == Some(name) {
            return Err(GitError::Refused(
                "cannot delete the checked-out branch".into(),
            ));
        }
        self.run(["branch", if force { "-D" } else { "-d" }, name])
    }

    pub fn merge(&self, name: &str) -> Result<CmdOutput> {
        if name.starts_with('-') {
            return Err(GitError::Invalid {
                kind: "branch",
                value: name.into(),
            });
        }
        self.run_unchecked(["merge", "--no-edit", name])
    }

    pub fn merge_abort(&self) -> Result<CmdOutput> {
        self.run(["merge", "--abort"])
    }

    /// Resolve a conflicted file by taking one side, then stage it.
    pub fn resolve_conflict(&self, path: &str, side: ConflictSide) -> Result<CmdOutput> {
        match side {
            ConflictSide::Ours => self.run(["checkout", "--ours", "--", path])?,
            ConflictSide::Theirs => self.run(["checkout", "--theirs", "--", path])?,
            ConflictSide::Manual => self.run(["add", "--", path])?,
        };
        self.run(["add", "--", path])
    }

    // ------------------------------------------------------------------
    // Remotes & sync
    // ------------------------------------------------------------------

    pub fn remotes(&self) -> Result<Vec<Remote>> {
        Ok(parse_remotes(&self.raw(["remote", "-v"])?))
    }

    pub fn add_remote(&self, name: &str, url: &str) -> Result<CmdOutput> {
        validate_remote_name(name)?;
        validate_url(url)?;
        self.run(["remote", "add", name, url])
    }

    pub fn set_remote_url(&self, name: &str, url: &str) -> Result<CmdOutput> {
        validate_remote_name(name)?;
        validate_url(url)?;
        self.run(["remote", "set-url", name, url])
    }

    pub fn remove_remote(&self, name: &str) -> Result<CmdOutput> {
        validate_remote_name(name)?;
        self.run(["remote", "remove", name])
    }

    pub fn fetch(&self, remote: Option<&str>) -> Result<CmdOutput> {
        match remote {
            Some(r) => {
                validate_remote_name(r)?;
                self.run(["fetch", "--prune", r])
            }
            None => self.run(["fetch", "--all", "--prune"]),
        }
    }

    pub fn pull(&self, mode: PullMode) -> Result<CmdOutput> {
        let flag = match mode {
            PullMode::FastForwardOnly => "--ff-only",
            PullMode::Rebase => "--rebase",
            PullMode::Merge => "--no-rebase",
        };
        self.run(["pull", flag])
    }

    /// Push a branch. Never forced. `set_upstream` adds `-u`.
    pub fn push(&self, remote: &str, branch: &str, set_upstream: bool) -> Result<CmdOutput> {
        validate_remote_name(remote)?;
        validate_branch_name(branch)?;
        let refspec = format!("refs/heads/{branch}:refs/heads/{branch}");
        let mut args = vec!["push", "--porcelain"];
        if set_upstream {
            args.push("-u");
        }
        args.extend([remote, refspec.as_str()]);
        let out = self.run(args)?;
        if set_upstream {
            let _ = self.run([
                "branch",
                &format!("--set-upstream-to={remote}/{branch}"),
                branch,
            ]);
        }
        Ok(out)
    }

    pub fn push_tag(&self, remote: &str, tag: &str) -> Result<CmdOutput> {
        validate_remote_name(remote)?;
        validate_tag_name(tag)?;
        self.run(["push", remote, &format!("refs/tags/{tag}")])
    }

    /// Check whether `remote` has `branch` and return its SHA (verification after push).
    pub fn remote_branch_sha(&self, remote: &str, branch: &str) -> Result<Option<String>> {
        validate_remote_name(remote)?;
        let out = self.raw([
            "ls-remote",
            "--heads",
            remote,
            &format!("refs/heads/{branch}"),
        ])?;
        Ok(out.split_whitespace().next().map(String::from))
    }

    // ------------------------------------------------------------------
    // Stash & tags
    // ------------------------------------------------------------------

    pub fn stashes(&self) -> Result<Vec<Stash>> {
        let raw = self.raw(["stash", "list", "--format=%gd%x1f%H%x1f%ct%x1f%gs"])?;
        Ok(raw
            .lines()
            .filter_map(|l| {
                let p: Vec<&str> = l.split('\x1f').collect();
                (p.len() == 4).then(|| Stash {
                    index: p[0]
                        .trim_start_matches("stash@{")
                        .trim_end_matches('}')
                        .parse()
                        .unwrap_or(0),
                    sha: p[1].into(),
                    date: p[2].parse().unwrap_or(0),
                    message: p[3].into(),
                })
            })
            .collect())
    }

    pub fn stash_push(&self, message: &str, include_untracked: bool) -> Result<CmdOutput> {
        let mut args = vec!["stash", "push"];
        if include_untracked {
            args.push("--include-untracked");
        }
        if !message.trim().is_empty() {
            args.extend(["-m", message]);
        }
        self.run(args)
    }

    pub fn stash_apply(&self, index: usize, pop: bool) -> Result<CmdOutput> {
        let r = format!("stash@{{{index}}}");
        self.run(["stash", if pop { "pop" } else { "apply" }, &r])
    }

    /// Drop a stash entry. **Destructive**; callers must confirm.
    pub fn stash_drop(&self, index: usize) -> Result<CmdOutput> {
        self.run(["stash", "drop", &format!("stash@{{{index}}}")])
    }

    pub fn tags(&self) -> Result<Vec<Tag>> {
        let raw = self.raw(["for-each-ref", "--sort=-creatordate", "--format=%(refname:short)%1f%(objectname)%1f%(*objectname)%1f%(creatordate:unix)%1f%(contents:subject)", "refs/tags"])?;
        Ok(raw
            .lines()
            .filter_map(|l| {
                let p: Vec<&str> = l.split('\x1f').collect();
                (p.len() == 5).then(|| Tag {
                    name: p[0].into(),
                    target: if p[2].is_empty() {
                        p[1].into()
                    } else {
                        p[2].into()
                    },
                    annotated: !p[2].is_empty(),
                    date: p[3].parse().unwrap_or(0),
                    message: p[4].into(),
                })
            })
            .collect())
    }

    pub fn create_tag(
        &self,
        name: &str,
        message: Option<&str>,
        target: Option<&str>,
    ) -> Result<CmdOutput> {
        validate_tag_name(name)?;
        let mut args = vec!["tag"];
        if let Some(m) = message.filter(|m| !m.trim().is_empty()) {
            args.extend(["-a", name, "-m", m]);
        } else {
            args.push(name);
        }
        if let Some(t) = target {
            if t.starts_with('-') {
                return Err(GitError::Invalid {
                    kind: "target",
                    value: t.into(),
                });
            }
            args.push(t);
        }
        self.run(args)
    }

    // ------------------------------------------------------------------
    // LFS
    // ------------------------------------------------------------------

    pub fn lfs_tracked_patterns(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join(".gitattributes"))
            .map(|s| {
                s.lines()
                    .filter(|l| l.contains("filter=lfs"))
                    .filter_map(|l| l.split_whitespace().next().map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn lfs_track(&self, patterns: &[String]) -> Result<CmdOutput> {
        if lfs_version().is_none() {
            return Err(GitError::Refused(
                "Git LFS is not installed. Install it from https://git-lfs.com".into(),
            ));
        }
        self.run(["lfs", "install", "--local"])?;
        let mut args = vec!["lfs", "track", "--"];
        args.extend(patterns.iter().map(|s| s.as_str()));
        self.run(args)
    }

    /// Files tracked in the index (for publish previews).
    pub fn tracked_files(&self) -> Result<Vec<String>> {
        Ok(self
            .raw(["ls-files", "-z"])?
            .split('\0')
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect())
    }

    /// Files that would be added by `git add --all` (untracked, not ignored).
    pub fn untracked_files(&self) -> Result<Vec<String>> {
        Ok(self
            .raw(["ls-files", "-z", "--others", "--exclude-standard"])?
            .split('\0')
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect())
    }

    pub fn is_ignored(&self, path: &str) -> bool {
        self.run_unchecked(["check-ignore", "-q", "--", path])
            .map(|o| o.code == 0)
            .unwrap_or(false)
    }
}

#[derive(Debug, Clone, Copy, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum PullMode {
    FastForwardOnly,
    Rebase,
    Merge,
}

#[derive(Debug, Clone, Copy, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ConflictSide {
    Ours,
    Theirs,
    Manual,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub name: Option<String>,
    pub email: Option<String>,
    pub global_name: Option<String>,
    pub global_email: Option<String>,
}

/// Minimal base64 so the git crate does not need another dependency.
mod base64_lite {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    pub fn encode(input: &[u8]) -> String {
        let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
        for chunk in input.chunks(3) {
            let b = [
                chunk[0],
                *chunk.get(1).unwrap_or(&0),
                *chunk.get(2).unwrap_or(&0),
            ];
            let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
            out.push(T[(n >> 18) as usize & 63] as char);
            out.push(T[(n >> 12) as usize & 63] as char);
            out.push(if chunk.len() > 1 {
                T[(n >> 6) as usize & 63] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                T[n as usize & 63] as char
            } else {
                '='
            });
        }
        out
    }
    #[test]
    fn b64() {
        assert_eq!(encode(b"x-access-token:abc"), "eC1hY2Nlc3MtdG9rZW46YWJj");
        assert_eq!(encode(b"a"), "YQ==");
    }
}
