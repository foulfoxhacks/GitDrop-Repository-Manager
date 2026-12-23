// SPDX-License-Identifier: Apache-2.0
//! Git commands. Everything runs off the UI thread. There is intentionally
//! no force-push, hard reset or history-rewrite command.

use crate::{emit_event, git, local_event, AppState, Res, E};
use gitdrop_git::*;
use serde::Serialize;
use std::path::PathBuf;
use tauri::{AppHandle, State};

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    tokio::task::spawn_blocking(f).await.e()?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitEnv {
    git: Option<String>,
    lfs: Option<String>,
}

#[tauri::command]
pub async fn git_env() -> Res<GitEnv> {
    blocking(|| {
        Ok(GitEnv {
            git: git_version(),
            lfs: lfs_version(),
        })
    })
    .await
}

#[tauri::command]
pub async fn git_status(state: State<'_, AppState>, root: String) -> Res<RepoStatus> {
    let g = git(&state, &root)?;
    blocking(move || g.status().e()).await
}

#[tauri::command]
pub async fn git_stage(state: State<'_, AppState>, root: String, paths: Vec<String>) -> Res<()> {
    let g = git(&state, &root)?;
    blocking(move || g.stage(&paths).map(|_| ()).e()).await
}

#[tauri::command]
pub async fn git_unstage(state: State<'_, AppState>, root: String, paths: Vec<String>) -> Res<()> {
    let g = git(&state, &root)?;
    blocking(move || g.unstage(&paths).map(|_| ()).e()).await
}

#[tauri::command]
pub async fn git_stage_all(state: State<'_, AppState>, root: String) -> Res<()> {
    let g = git(&state, &root)?;
    blocking(move || g.stage_all().map(|_| ()).e()).await
}

/// Destructive: the UI shows the diff and asks for confirmation first.
#[tauri::command]
pub async fn git_discard(
    state: State<'_, AppState>,
    root: String,
    paths: Vec<String>,
    confirmed: bool,
) -> Res<()> {
    if !confirmed {
        return Err("discarding changes requires confirmation".into());
    }
    let g = git(&state, &root)?;
    blocking(move || g.discard(&paths).map(|_| ()).e()).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitResult {
    sha: String,
    branch: String,
}

/// Commit the index. Staged files are scanned for secrets first; findings
/// block the commit unless `allow_secrets` is set (after the user confirmed).
#[tauri::command]
pub async fn git_commit(
    app: AppHandle,
    state: State<'_, AppState>,
    root: String,
    message: String,
    allow_secrets: bool,
) -> Res<CommitResult> {
    let g = git(&state, &root)?;
    let top = PathBuf::from(&root);
    let (sha, branch) = blocking(move || {
        let st = g.status().e()?;
        let staged: Vec<String> = st
            .entries
            .iter()
            .filter(|e| e.staged && e.index != 'D')
            .map(|e| e.path.clone())
            .collect();
        if staged.is_empty() {
            return Err("nothing is staged".into());
        }
        if !allow_secrets {
            let findings: Vec<_> = staged
                .iter()
                .flat_map(|p| gitdrop_security::scan_file(g.dir(), &g.dir().join(p)))
                .collect();
            if !findings.is_empty() {
                let list: Vec<String> = findings
                    .iter()
                    .take(8)
                    .map(|f| format!("{}:{} — {}", f.path, f.line, f.description))
                    .collect();
                return Err(format!(
                    "SECRETS_DETECTED\nPossible secrets in staged files:\n{}",
                    list.join("\n")
                ));
            }
        }
        let sha = g.commit(&message, false).e()?;
        Ok((sha, g.current_branch().unwrap_or_default()))
    })
    .await?;
    emit_event(
        &app,
        Some(top.clone()),
        local_event(
            "commit.created",
            &top,
            &branch,
            "success",
            &sha,
            &format!("Commit {}", &sha[..7]),
        ),
    )
    .await;
    Ok(CommitResult { sha, branch })
}

#[tauri::command]
pub async fn git_diff(
    state: State<'_, AppState>,
    root: String,
    path: String,
    staged: bool,
) -> Res<String> {
    let g = git(&state, &root)?;
    blocking(move || g.diff_file(&path, staged).e()).await
}

#[tauri::command]
pub async fn git_log(
    state: State<'_, AppState>,
    root: String,
    limit: usize,
    skip: usize,
    all: bool,
    path: Option<String>,
) -> Res<Vec<Commit>> {
    let g = git(&state, &root)?;
    blocking(move || {
        g.log(
            limit,
            skip,
            if all { Some("--all") } else { None },
            path.as_deref(),
        )
        .e()
    })
    .await
}

#[tauri::command]
pub async fn git_show(state: State<'_, AppState>, root: String, sha: String) -> Res<CommitDetail> {
    let g = git(&state, &root)?;
    blocking(move || g.show(&sha).e()).await
}

#[tauri::command]
pub async fn git_show_file_diff(
    state: State<'_, AppState>,
    root: String,
    sha: String,
    path: String,
) -> Res<String> {
    let g = git(&state, &root)?;
    blocking(move || g.show_file_diff(&sha, &path).e()).await
}

#[tauri::command]
pub async fn git_branches(state: State<'_, AppState>, root: String) -> Res<Vec<Branch>> {
    let g = git(&state, &root)?;
    blocking(move || g.branches().e()).await
}

#[tauri::command]
pub async fn git_create_branch(
    app: AppHandle,
    state: State<'_, AppState>,
    root: String,
    name: String,
    start: Option<String>,
    checkout: bool,
) -> Res<()> {
    let g = git(&state, &root)?;
    let n = name.clone();
    blocking(move || {
        g.create_branch(&n, start.as_deref(), checkout)
            .map(|_| ())
            .e()
    })
    .await?;
    let top = PathBuf::from(&root);
    emit_event(
        &app,
        Some(top.clone()),
        local_event(
            "branch.created",
            &top,
            &name,
            "success",
            "",
            &format!("Branch {name} created"),
        ),
    )
    .await;
    Ok(())
}

#[tauri::command]
pub async fn git_checkout(state: State<'_, AppState>, root: String, name: String) -> Res<String> {
    let g = git(&state, &root)?;
    blocking(move || {
        g.checkout(&name)
            .map(|o| format!("{}{}", o.stdout, o.stderr))
            .e()
    })
    .await
}

/// `force` deletes an unmerged branch and needs `confirmed`.
#[tauri::command]
pub async fn git_delete_branch(
    app: AppHandle,
    state: State<'_, AppState>,
    root: String,
    name: String,
    force: bool,
    confirmed: bool,
) -> Res<()> {
    if !confirmed {
        return Err("deleting a branch requires confirmation".into());
    }
    let g = git(&state, &root)?;
    let n = name.clone();
    blocking(move || g.delete_branch(&n, force).map(|_| ()).e()).await?;
    let top = PathBuf::from(&root);
    emit_event(
        &app,
        Some(top.clone()),
        local_event(
            "branch.deleted",
            &top,
            &name,
            "success",
            "",
            &format!("Branch {name} deleted"),
        ),
    )
    .await;
    Ok(())
}

#[tauri::command]
pub async fn git_merge(state: State<'_, AppState>, root: String, name: String) -> Res<CmdOutput> {
    let g = git(&state, &root)?;
    blocking(move || g.merge(&name).e()).await
}

#[tauri::command]
pub async fn git_merge_abort(state: State<'_, AppState>, root: String, confirmed: bool) -> Res<()> {
    if !confirmed {
        return Err("aborting a merge requires confirmation".into());
    }
    let g = git(&state, &root)?;
    blocking(move || g.merge_abort().map(|_| ()).e()).await
}

#[tauri::command]
pub async fn git_resolve(
    state: State<'_, AppState>,
    root: String,
    path: String,
    side: ConflictSide,
) -> Res<()> {
    let g = git(&state, &root)?;
    blocking(move || g.resolve_conflict(&path, side).map(|_| ()).e()).await
}

#[tauri::command]
pub async fn git_remotes(state: State<'_, AppState>, root: String) -> Res<Vec<Remote>> {
    let g = git(&state, &root)?;
    blocking(move || g.remotes().e()).await
}

#[tauri::command]
pub async fn git_add_remote(
    state: State<'_, AppState>,
    root: String,
    name: String,
    url: String,
) -> Res<()> {
    let g = git(&state, &root)?;
    blocking(move || g.add_remote(&name, &url).map(|_| ()).e()).await
}

#[tauri::command]
pub async fn git_set_remote_url(
    state: State<'_, AppState>,
    root: String,
    name: String,
    url: String,
) -> Res<()> {
    let g = git(&state, &root)?;
    blocking(move || g.set_remote_url(&name, &url).map(|_| ()).e()).await
}

#[tauri::command]
pub async fn git_remove_remote(
    state: State<'_, AppState>,
    root: String,
    name: String,
    confirmed: bool,
) -> Res<()> {
    if !confirmed {
        return Err("removing a remote requires confirmation".into());
    }
    let g = git(&state, &root)?;
    blocking(move || g.remove_remote(&name).map(|_| ()).e()).await
}

#[tauri::command]
pub async fn git_fetch(
    state: State<'_, AppState>,
    root: String,
    remote: Option<String>,
) -> Res<CmdOutput> {
    let g = git(&state, &root)?;
    blocking(move || g.fetch(remote.as_deref()).e()).await
}

#[tauri::command]
pub async fn git_pull(state: State<'_, AppState>, root: String, mode: PullMode) -> Res<CmdOutput> {
    let g = git(&state, &root)?;
    blocking(move || g.pull(mode).e()).await
}

#[tauri::command]
pub async fn git_push(
    app: AppHandle,
    state: State<'_, AppState>,
    root: String,
    remote: String,
    branch: String,
    set_upstream: bool,
) -> Res<CmdOutput> {
    let g = git(&state, &root)?;
    let (r, b) = (remote.clone(), branch.clone());
    let res = blocking(move || {
        let out = g.push(&r, &b, set_upstream).e()?;
        Ok((out, g.head_oid().unwrap_or_default()))
    })
    .await;
    let top = PathBuf::from(&root);
    match res {
        Ok((out, sha)) => {
            emit_event(
                &app,
                Some(top.clone()),
                local_event(
                    "push.completed",
                    &top,
                    &branch,
                    "success",
                    &sha,
                    &format!("Pushed {branch} to {remote}"),
                ),
            )
            .await;
            Ok(out)
        }
        Err(e) => {
            let hint = if e.contains("rejected") || e.contains("non-fast-forward") {
                "\n\nThe remote has commits you don't have. Pull (rebase or merge) first — GitDrop never force-pushes."
            } else {
                ""
            };
            Err(format!("{e}{hint}"))
        }
    }
}

#[tauri::command]
pub async fn git_stashes(state: State<'_, AppState>, root: String) -> Res<Vec<Stash>> {
    let g = git(&state, &root)?;
    blocking(move || g.stashes().e()).await
}

#[tauri::command]
pub async fn git_stash_push(
    state: State<'_, AppState>,
    root: String,
    message: String,
    include_untracked: bool,
) -> Res<()> {
    let g = git(&state, &root)?;
    blocking(move || g.stash_push(&message, include_untracked).map(|_| ()).e()).await
}

#[tauri::command]
pub async fn git_stash_apply(
    state: State<'_, AppState>,
    root: String,
    index: usize,
    pop: bool,
) -> Res<()> {
    let g = git(&state, &root)?;
    blocking(move || g.stash_apply(index, pop).map(|_| ()).e()).await
}

#[tauri::command]
pub async fn git_stash_drop(
    state: State<'_, AppState>,
    root: String,
    index: usize,
    confirmed: bool,
) -> Res<()> {
    if !confirmed {
        return Err("dropping a stash requires confirmation".into());
    }
    let g = git(&state, &root)?;
    blocking(move || g.stash_drop(index).map(|_| ()).e()).await
}

#[tauri::command]
pub async fn git_tags(state: State<'_, AppState>, root: String) -> Res<Vec<Tag>> {
    let g = git(&state, &root)?;
    blocking(move || g.tags().e()).await
}

#[tauri::command]
pub async fn git_create_tag(
    state: State<'_, AppState>,
    root: String,
    name: String,
    message: Option<String>,
    target: Option<String>,
) -> Res<()> {
    let g = git(&state, &root)?;
    blocking(move || {
        g.create_tag(&name, message.as_deref(), target.as_deref())
            .map(|_| ())
            .e()
    })
    .await
}

#[tauri::command]
pub async fn git_push_tag(
    state: State<'_, AppState>,
    root: String,
    remote: String,
    tag: String,
) -> Res<()> {
    let g = git(&state, &root)?;
    blocking(move || g.push_tag(&remote, &tag).map(|_| ()).e()).await
}

#[tauri::command]
pub async fn git_identity(root: Option<String>) -> Res<Identity> {
    blocking(move || {
        let dir = root.map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        Ok(Git::new(dir).identity())
    })
    .await
}

#[tauri::command]
pub async fn git_set_identity(
    root: Option<String>,
    name: String,
    email: String,
    global: bool,
) -> Res<()> {
    blocking(move || {
        let dir = root.map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        Git::new(dir).set_identity(&name, &email, global).e()
    })
    .await
}

#[tauri::command]
pub async fn git_init(app: AppHandle, root: String, branch: String) -> Res<()> {
    let r = root.clone();
    let b = branch.clone();
    blocking(move || {
        let g = Git::new(&r);
        if g.is_repo() {
            return Err("this folder is already inside a Git repository".into());
        }
        g.init(&b).map(|_| ()).e()
    })
    .await?;
    let top = PathBuf::from(&root);
    emit_event(
        &app,
        Some(top.clone()),
        local_event(
            "repo.initialized",
            &top,
            &branch,
            "success",
            "",
            "Repository initialized",
        ),
    )
    .await;
    Ok(())
}

#[tauri::command]
pub async fn git_clone(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
    dest: String,
) -> Res<String> {
    let token = state.token();
    let d = PathBuf::from(&dest);
    let u = url.clone();
    blocking(move || Git::clone_repo(&u, &d, token).map(|_| ()).e()).await?;
    let top = PathBuf::from(&dest);
    emit_event(
        &app,
        Some(top.clone()),
        local_event(
            "repo.cloned",
            &top,
            "",
            "success",
            "",
            &format!("Cloned {}", gitdrop_security::redact(&url)),
        ),
    )
    .await;
    Ok(dest)
}

#[tauri::command]
pub async fn git_lfs_track(
    state: State<'_, AppState>,
    root: String,
    patterns: Vec<String>,
) -> Res<String> {
    let g = git(&state, &root)?;
    blocking(move || g.lfs_track(&patterns).map(|o| o.stdout).e()).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileGitInfo {
    status: Option<StatusEntry>,
    history: Vec<Commit>,
    lfs: bool,
    ignored: bool,
}

/// Git details for the inspector panel.
#[tauri::command]
pub async fn git_file_info(
    state: State<'_, AppState>,
    root: String,
    path: String,
) -> Res<FileGitInfo> {
    let g = git(&state, &root)?;
    blocking(move || {
        if !g.is_repo() {
            return Ok(FileGitInfo {
                status: None,
                history: vec![],
                lfs: false,
                ignored: false,
            });
        }
        let st = g.status().ok();
        let status = st.and_then(|s| s.entries.into_iter().find(|e| e.path == path));
        let history = g.log(20, 0, None, Some(&path)).unwrap_or_default();
        let ext = std::path::Path::new(&path)
            .extension()
            .map(|e| format!("*.{}", e.to_string_lossy().to_lowercase()))
            .unwrap_or_default();
        let lfs = g
            .lfs_tracked_patterns()
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&ext) || p == &path);
        Ok(FileGitInfo {
            status,
            history,
            lfs,
            ignored: g.is_ignored(&path),
        })
    })
    .await
}
