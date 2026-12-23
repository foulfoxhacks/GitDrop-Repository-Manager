// SPDX-License-Identifier: Apache-2.0
//! Repository diagnostics with actionable repair suggestions.

use crate::{git_version, lfs_version, Git};
use gitdrop_core::project::{self, ProjectKind, GITHUB_FILE_LIMIT, LARGE_FILE_WARN};
use serde::Serialize;
use std::path::Path;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    pub id: &'static str,
    /// `error`, `warning` or `info`.
    pub severity: &'static str,
    pub title: String,
    pub detail: String,
    pub fix: String,
    /// Optional action the UI/CLI can offer as a one-click repair.
    pub action: Option<&'static str>,
}

fn d(
    id: &'static str,
    severity: &'static str,
    title: impl Into<String>,
    detail: impl Into<String>,
    fix: impl Into<String>,
    action: Option<&'static str>,
) -> Diagnostic {
    Diagnostic {
        id,
        severity,
        title: title.into(),
        detail: detail.into(),
        fix: fix.into(),
        action,
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthReport {
    pub score: u8,
    pub diagnostics: Vec<Diagnostic>,
    pub project: project::ProjectInfo,
}

/// Run all diagnostics for `dir`.
pub fn diagnose(dir: &Path) -> HealthReport {
    let mut out = Vec::new();
    let info = project::detect(dir);
    if git_version().is_none() {
        out.push(d(
            "git-missing",
            "error",
            "Git is not installed",
            "GitDrop needs the git command-line tool.",
            "Install Git from https://git-scm.com/downloads and restart GitDrop.",
            None,
        ));
        return finish(out, info);
    }
    let git = Git::new(dir);
    let id = git.identity();
    if id.name.is_none() || id.email.is_none() {
        out.push(d(
            "identity",
            "error",
            "Git identity is not configured",
            "Commits need a user.name and user.email.",
            "Set your name and email (globally or for this repository).",
            Some("set-identity"),
        ));
    }
    if !git.is_repo() {
        out.push(d(
            "not-repo",
            "info",
            "Not a Git repository",
            "This folder is not tracked by Git yet.",
            "Initialize a repository to start tracking changes.",
            Some("init"),
        ));
        common_files(&info, &mut out);
        return finish(out, info);
    }
    match git.status() {
        Ok(st) => {
            if st.detached {
                out.push(d(
                    "detached",
                    "warning",
                    "Detached HEAD",
                    "You are not on a branch; new commits can be lost when switching.",
                    "Create a branch from here or check out an existing branch.",
                    Some("create-branch"),
                ));
            }
            if st.merging || st.rebasing || st.cherry_picking {
                let what = if st.merging {
                    "merge"
                } else if st.rebasing {
                    "rebase"
                } else {
                    "cherry-pick"
                };
                out.push(d(
                    "in-progress",
                    "warning",
                    format!("A {what} is in progress"),
                    "The repository is in the middle of an operation.",
                    format!("Resolve conflicts and commit, or abort the {what}."),
                    Some("open-conflicts"),
                ));
            }
            let conflicts = st.conflicted().len();
            if conflicts > 0 {
                out.push(d(
                    "conflicts",
                    "error",
                    format!("{conflicts} conflicted file(s)"),
                    "Merge conflicts must be resolved before committing.",
                    "Open the conflict resolver.",
                    Some("open-conflicts"),
                ));
            }
            if st.diverged() {
                out.push(d(
                    "diverged",
                    "warning",
                    "Branch has diverged",
                    format!(
                        "{} local and {} remote commit(s) differ.",
                        st.ahead, st.behind
                    ),
                    "Pull with rebase or merge, then push. GitDrop never force-pushes.",
                    Some("pull"),
                ));
            } else if st.behind > 0 {
                out.push(d(
                    "behind",
                    "info",
                    format!("{} commit(s) behind upstream", st.behind),
                    "The remote branch has new commits.",
                    "Pull to update.",
                    Some("pull"),
                ));
            } else if st.ahead > 0 {
                out.push(d(
                    "ahead",
                    "info",
                    format!("{} commit(s) not pushed", st.ahead),
                    "Local commits are not on the remote yet.",
                    "Push to publish them.",
                    Some("push"),
                ));
            }
            if !st.is_clean() {
                out.push(d(
                    "dirty",
                    "info",
                    format!("{} uncommitted change(s)", st.entries.len()),
                    "There are changes that are not committed.",
                    "Review and commit them in Changes.",
                    Some("open-changes"),
                ));
            }
            if st.upstream.is_none() && !st.detached && st.head_oid.is_some() {
                out.push(d(
                    "no-upstream",
                    "info",
                    "Branch has no upstream",
                    "This branch does not track a remote branch.",
                    "Push with 'set upstream' to publish it.",
                    Some("push"),
                ));
            }
        }
        Err(e) => out.push(d(
            "status-failed",
            "error",
            "Could not read repository status",
            e.to_string(),
            "Check that the repository is not corrupted (git fsck).",
            None,
        )),
    }
    match git.remotes() {
        Ok(r) if r.is_empty() => out.push(d(
            "no-remote",
            "info",
            "No remote configured",
            "This repository is local only.",
            "Publish it to GitHub with one click.",
            Some("publish"),
        )),
        Ok(r) => {
            for rem in r {
                let u = &rem.fetch_url;
                if u.contains('@')
                    && u.starts_with("http")
                    && u.contains(':')
                    && u.split('@')
                        .next()
                        .map(|s| s.matches(':').count() > 1)
                        .unwrap_or(false)
                {
                    out.push(d("remote-credentials", "error", format!("Remote '{}' embeds credentials", rem.name), "The remote URL contains a username/token, which is stored in plain text in .git/config.", "Replace it with a URL without credentials; GitDrop uses your OS credential vault.", Some("fix-remote")));
                }
            }
        }
        Err(_) => {}
    }
    if let Ok(b) = git.branches() {
        for br in b.iter().filter(|b| !b.remote && b.gone) {
            out.push(d(
                "upstream-gone",
                "info",
                format!("Upstream of '{}' was deleted", br.name),
                "The remote branch no longer exists.",
                "Delete the local branch if it is merged, or push it again.",
                None,
            ));
        }
    }
    common_files(&info, &mut out);

    // Sensitive & large files among files Git would track.
    let mut files = git.tracked_files().unwrap_or_default();
    files.extend(git.untracked_files().unwrap_or_default());
    let lfs_patterns = git.lfs_tracked_patterns();
    let mut sensitive = Vec::new();
    let mut large = Vec::new();
    let mut blocked = Vec::new();
    for f in &files {
        let p = dir.join(f);
        if gitdrop_security::sensitive_file_reason(&p).is_some() {
            sensitive.push(f.clone());
        }
        if let Ok(m) = std::fs::metadata(&p) {
            let ext = p
                .extension()
                .map(|e| format!("*.{}", e.to_string_lossy().to_lowercase()))
                .unwrap_or_default();
            let in_lfs = lfs_patterns
                .iter()
                .any(|pat| pat.eq_ignore_ascii_case(&ext));
            if m.len() >= GITHUB_FILE_LIMIT && !in_lfs {
                blocked.push(f.clone());
            } else if m.len() >= LARGE_FILE_WARN && !in_lfs {
                large.push(f.clone());
            }
        }
    }
    if !sensitive.is_empty() {
        out.push(d(
            "sensitive-files",
            "error",
            format!("{} sensitive file(s) could be committed", sensitive.len()),
            preview(&sensitive),
            "Add them to .gitignore and remove them from the index (git rm --cached).",
            Some("open-gitignore"),
        ));
    }
    if !blocked.is_empty() {
        out.push(d(
            "blocked-files",
            "error",
            format!("{} file(s) exceed GitHub's 100 MB limit", blocked.len()),
            preview(&blocked),
            "Track them with Git LFS or exclude them; GitHub will reject the push.",
            Some("lfs"),
        ));
    }
    if !large.is_empty() {
        out.push(d(
            "large-files",
            "warning",
            format!("{} large file(s) over 10 MB", large.len()),
            preview(&large),
            "Consider tracking these with Git LFS.",
            Some("lfs"),
        ));
    }
    if !lfs_patterns.is_empty() && lfs_version().is_none() {
        out.push(d(
            "lfs-missing",
            "error",
            "Git LFS is used but not installed",
            ".gitattributes contains LFS filters.",
            "Install Git LFS from https://git-lfs.com and run 'git lfs install'.",
            None,
        ));
    }
    if info.kinds.contains(&ProjectKind::Unity) && !git.is_ignored("Library/x") {
        out.push(d(
            "unity-library",
            "warning",
            "Unity Library folder is not ignored",
            "Library/ is generated and very large.",
            "Use the Unity .gitignore template.",
            Some("open-gitignore"),
        ));
    }
    finish(out, info)
}

fn preview(list: &[String]) -> String {
    let mut s = list.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
    if list.len() > 5 {
        s.push_str(&format!(" and {} more", list.len() - 5));
    }
    s
}

fn common_files(info: &project::ProjectInfo, out: &mut Vec<Diagnostic>) {
    if !info.has_gitignore {
        out.push(d(
            "no-gitignore",
            "warning",
            "Missing .gitignore",
            "Build output and secrets may be committed by accident.",
            "Generate a .gitignore for this project type.",
            Some("add-gitignore"),
        ));
    }
    if !info.has_readme {
        out.push(d(
            "no-readme",
            "info",
            "Missing README",
            "A README explains what the project is.",
            "Create a README.md.",
            Some("add-readme"),
        ));
    }
    if !info.has_license {
        out.push(d(
            "no-license",
            "info",
            "Missing LICENSE",
            "Without a license, others may not legally use your code.",
            "Add a license file (MIT or Apache-2.0 are common).",
            Some("add-license"),
        ));
    }
}

fn finish(diagnostics: Vec<Diagnostic>, project: project::ProjectInfo) -> HealthReport {
    let penalty: u32 = diagnostics
        .iter()
        .map(|d| match d.severity {
            "error" => 20,
            "warning" => 8,
            _ => 2,
        })
        .sum();
    HealthReport {
        score: 100u32.saturating_sub(penalty) as u8,
        diagnostics,
        project,
    }
}
