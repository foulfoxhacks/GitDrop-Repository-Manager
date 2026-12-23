// SPDX-License-Identifier: Apache-2.0
//! GitHub commands: accounts, repositories, PRs/issues, Actions, releases and
//! syncing GitHub activity into the local event timeline.

use crate::{git, AppState, Res, E};
use gitdrop_app::accounts::{self, Account};
use gitdrop_core::store::EventRecord;
use gitdrop_github::auth::{self, DeviceCode, PollResult};
use gitdrop_github::*;
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

fn client_id(state: &AppState) -> Res<String> {
    let custom = state
        .store
        .lock()
        .unwrap()
        .get_setting("github.clientId")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty());
    custom.or_else(auth::default_client_id).ok_or_else(|| {
        "No GitHub OAuth client ID is configured. Add one in Settings → Accounts (register an OAuth App with Device Flow enabled), or use 'Import from GitHub CLI'.".to_string()
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountsView {
    accounts: Vec<Account>,
    active: Option<String>,
    gh_cli_available: bool,
    device_flow_available: bool,
}

#[tauri::command]
pub async fn gh_accounts(state: State<'_, AppState>) -> Res<AccountsView> {
    let (accounts, active, has_custom) = {
        let s = state.store.lock().unwrap();
        (
            accounts::list(&s),
            accounts::active_login(&s),
            s.get_setting("github.clientId")
                .ok()
                .flatten()
                .map(|v| !v.is_empty())
                .unwrap_or(false),
        )
    };
    let gh = tokio::task::spawn_blocking(|| auth::gh_cli_token().is_some())
        .await
        .unwrap_or(false);
    Ok(AccountsView {
        accounts,
        active,
        gh_cli_available: gh,
        device_flow_available: has_custom || auth::default_client_id().is_some(),
    })
}

#[tauri::command]
pub fn gh_set_active(state: State<'_, AppState>, login: String) -> Res<()> {
    accounts::set_active(&state.store.lock().unwrap(), &login).e()
}

#[tauri::command]
pub async fn gh_device_start(state: State<'_, AppState>, private_repos: bool) -> Res<DeviceCode> {
    let cid = client_id(&state)?;
    auth::start_device_flow(WEB, &cid, auth::scopes(private_repos))
        .await
        .e()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PollView {
    state: String,
    interval: Option<u64>,
    account: Option<Account>,
}

/// Poll once. On success the token goes straight into the OS vault; it is
/// never returned to the web view.
#[tauri::command]
pub async fn gh_device_poll(state: State<'_, AppState>, device_code: String) -> Res<PollView> {
    let cid = client_id(&state)?;
    let r = auth::poll_device_flow(WEB, &cid, &device_code).await.e()?;
    Ok(match r {
        PollResult::Token { token, .. } => {
            let acct = accounts::add_with_token(&state.store, token, "device-flow")
                .await
                .e()?;
            PollView {
                state: "done".into(),
                interval: None,
                account: Some(acct),
            }
        }
        PollResult::Pending => PollView {
            state: "pending".into(),
            interval: None,
            account: None,
        },
        PollResult::SlowDown { interval } => PollView {
            state: "slowDown".into(),
            interval: Some(interval),
            account: None,
        },
        PollResult::Denied => PollView {
            state: "denied".into(),
            interval: None,
            account: None,
        },
        PollResult::Expired => PollView {
            state: "expired".into(),
            interval: None,
            account: None,
        },
    })
}

#[tauri::command]
pub async fn gh_import_cli(state: State<'_, AppState>) -> Res<Account> {
    let token = tokio::task::spawn_blocking(auth::gh_cli_token)
        .await
        .e()?
        .ok_or("The GitHub CLI is not signed in. Run `gh auth login` first.")?;
    accounts::add_with_token(&state.store, token, "gh-cli")
        .await
        .e()
}

#[tauri::command]
pub fn gh_sign_out(state: State<'_, AppState>, login: String) -> Res<()> {
    accounts::remove(&state.store.lock().unwrap(), &login).e()
}

#[tauri::command]
pub async fn gh_repos(state: State<'_, AppState>) -> Res<Vec<Repo>> {
    state.client().my_repos(10).await.e()
}

#[tauri::command]
pub async fn gh_search(state: State<'_, AppState>, query: String) -> Res<Vec<Repo>> {
    state.client().search_repos(&query).await.e()
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Slug {
    owner: String,
    name: String,
    remote: String,
}

/// GitHub owner/name for a workspace, from its remotes (origin preferred).
#[tauri::command]
pub async fn gh_slug(state: State<'_, AppState>, root: String) -> Res<Option<Slug>> {
    let g = git(&state, &root)?;
    tokio::task::spawn_blocking(move || {
        if !g.is_repo() {
            return Ok(None);
        }
        let mut remotes = g.remotes().e()?;
        remotes.sort_by_key(|r| if r.name == "origin" { 0 } else { 1 });
        Ok(remotes.iter().find_map(|r| {
            r.github_slug().map(|(owner, name)| Slug {
                owner,
                name,
                remote: r.name.clone(),
            })
        }))
    })
    .await
    .e()?
}

#[tauri::command]
pub async fn gh_repo(state: State<'_, AppState>, owner: String, name: String) -> Res<Repo> {
    state.client().repo(&owner, &name).await.e()
}

#[tauri::command]
pub async fn gh_contents(
    state: State<'_, AppState>,
    owner: String,
    name: String,
    path: String,
    git_ref: Option<String>,
) -> Res<Vec<ContentItem>> {
    state
        .client()
        .contents(&owner, &name, &path, git_ref.as_deref())
        .await
        .e()
}

#[tauri::command]
pub async fn gh_issues(
    state: State<'_, AppState>,
    owner: String,
    name: String,
    issue_state: String,
) -> Res<Vec<Issue>> {
    state.client().issues(&owner, &name, &issue_state).await.e()
}

#[tauri::command]
pub async fn gh_pulls(
    state: State<'_, AppState>,
    owner: String,
    name: String,
    pr_state: String,
) -> Res<Vec<PullRequest>> {
    state.client().pulls(&owner, &name, &pr_state).await.e()
}

#[tauri::command]
pub async fn gh_reviews(
    state: State<'_, AppState>,
    owner: String,
    name: String,
    number: u64,
) -> Res<Vec<Review>> {
    state.client().pull_reviews(&owner, &name, number).await.e()
}

#[tauri::command]
pub async fn gh_protection(
    state: State<'_, AppState>,
    owner: String,
    name: String,
    branch: String,
) -> Res<Option<serde_json::Value>> {
    state
        .client()
        .branch_protection(&owner, &name, &branch)
        .await
        .e()
}

#[tauri::command]
pub async fn gh_workflows(
    state: State<'_, AppState>,
    owner: String,
    name: String,
) -> Res<Vec<Workflow>> {
    state.client().workflows(&owner, &name).await.e()
}

#[tauri::command]
pub async fn gh_runs(
    state: State<'_, AppState>,
    owner: String,
    name: String,
    branch: Option<String>,
) -> Res<Vec<WorkflowRun>> {
    state
        .client()
        .runs(&owner, &name, branch.as_deref(), 30)
        .await
        .e()
}

#[tauri::command]
pub async fn gh_jobs(
    state: State<'_, AppState>,
    owner: String,
    name: String,
    run_id: u64,
) -> Res<Vec<Job>> {
    state.client().jobs(&owner, &name, run_id).await.e()
}

#[tauri::command]
pub async fn gh_job_log(
    state: State<'_, AppState>,
    owner: String,
    name: String,
    job_id: u64,
) -> Res<String> {
    let log = state.client().job_log(&owner, &name, job_id).await.e()?;
    // Keep the tail; logs can be many MB.
    let max = 400_000;
    let start = log.len().saturating_sub(max);
    let start = (start..log.len())
        .find(|i| log.is_char_boundary(*i))
        .unwrap_or(0);
    Ok(gitdrop_security::redact(&log[start..]))
}

#[tauri::command]
pub async fn gh_rerun(
    state: State<'_, AppState>,
    owner: String,
    name: String,
    run_id: u64,
    failed_only: bool,
) -> Res<()> {
    state
        .client()
        .rerun(&owner, &name, run_id, failed_only)
        .await
        .e()
}

#[tauri::command]
pub async fn gh_cancel_run(
    state: State<'_, AppState>,
    owner: String,
    name: String,
    run_id: u64,
) -> Res<()> {
    state.client().cancel_run(&owner, &name, run_id).await.e()
}

#[tauri::command]
pub async fn gh_dispatch(
    state: State<'_, AppState>,
    owner: String,
    name: String,
    workflow_id: u64,
    git_ref: String,
) -> Res<()> {
    state
        .client()
        .dispatch(&owner, &name, workflow_id, &git_ref, serde_json::json!({}))
        .await
        .e()
}

#[tauri::command]
pub async fn gh_artifacts(
    state: State<'_, AppState>,
    owner: String,
    name: String,
    run_id: u64,
) -> Res<Vec<Artifact>> {
    state
        .client()
        .run_artifacts(&owner, &name, run_id)
        .await
        .e()
}

#[tauri::command]
pub async fn gh_releases(
    state: State<'_, AppState>,
    owner: String,
    name: String,
) -> Res<Vec<Release>> {
    state.client().releases(&owner, &name).await.e()
}

/// Create a GitHub release. Only ever called from an explicit user action
/// in the release wizard (draft by default).
#[tauri::command]
pub async fn gh_create_release(
    app: AppHandle,
    state: State<'_, AppState>,
    root: String,
    owner: String,
    name: String,
    release: CreateRelease,
) -> Res<Release> {
    let r = state
        .client()
        .create_release(&owner, &name, &release)
        .await
        .e()?;
    let top = std::path::PathBuf::from(&root);
    let ev = crate::local_event(
        "release.created",
        &top,
        "",
        "success",
        &r.tag_name,
        &format!(
            "Release {} {}",
            r.tag_name,
            if r.draft { "(draft)" } else { "" }
        ),
    );
    crate::emit_event(&app, Some(top), ev).await;
    Ok(r)
}

#[tauri::command]
pub async fn gh_upload_asset(
    state: State<'_, AppState>,
    owner: String,
    name: String,
    release_id: u64,
    file: String,
) -> Res<ReleaseAsset> {
    let c = state.client();
    let rel: Release = c
        .get(&format!("/repos/{owner}/{name}/releases/{release_id}"))
        .await
        .e()?;
    c.upload_asset(&rel, std::path::Path::new(&file)).await.e()
}

#[tauri::command]
pub fn gh_rate(state: State<'_, AppState>) -> Res<RateLimit> {
    Ok(state.client().rate_limit())
}

#[allow(clippy::too_many_arguments)]
fn gh_event(
    id: String,
    kind: &str,
    repo: &str,
    branch: &str,
    status: &str,
    ref_id: &str,
    message: String,
    ts: &str,
    detail: serde_json::Value,
) -> EventRecord {
    EventRecord {
        id,
        ts: parse_iso(ts).unwrap_or_else(gitdrop_core::now_ms),
        kind: kind.into(),
        repo: repo.into(),
        branch: branch.into(),
        source: "github".into(),
        status: status.into(),
        ref_id: ref_id.into(),
        message: gitdrop_security::redact(&message),
        detail: detail.to_string(),
    }
}

/// Parse `2026-01-02T03:04:05Z` into unix ms.
fn parse_iso(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 19 {
        return None;
    }
    let n = |a: usize, l: usize| s.get(a..a + l)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, se) = (
        n(0, 4)?,
        n(5, 2)?,
        n(8, 2)?,
        n(11, 2)?,
        n(14, 2)?,
        n(17, 2)?,
    );
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some((days * 86_400 + h * 3600 + mi * 60 + se) * 1000)
}

/// Pull recent GitHub activity (workflow runs, PRs, releases) into the local
/// timeline. Event ids are deterministic, so repeated syncs never duplicate.
/// The first sync for a repository records history silently (no
/// notifications for old activity).
#[tauri::command]
pub async fn gh_sync_events(
    app: AppHandle,
    state: State<'_, AppState>,
    root: String,
) -> Res<usize> {
    let slug = gh_slug(state.clone(), root.clone())
        .await?
        .ok_or("this repository has no GitHub remote")?;
    let c = state.client();
    if !c.has_token() {
        return Err("sign in to GitHub to sync activity".into());
    }
    let (o, n) = (slug.owner.as_str(), slug.name.as_str());
    let repo = gitdrop_app::repo_name(std::path::Path::new(&root));
    let mut events = Vec::new();
    for r in c.runs(o, n, None, 20).await.e()? {
        let title = r
            .display_title
            .clone()
            .or(r.name.clone())
            .unwrap_or_default();
        let wf = r.name.clone().unwrap_or_else(|| "workflow".into());
        let branch = r.head_branch.clone().unwrap_or_default();
        let detail = serde_json::json!({"url": r.html_url, "runId": r.id, "workflowId": r.workflow_id, "event": r.event});
        match (r.status.as_deref(), r.conclusion.as_deref()) {
            (Some("completed"), Some("success")) => events.push(gh_event(
                format!("gh:run:{}:{}:success", r.id, r.run_attempt),
                "workflow.succeeded",
                &repo,
                &branch,
                "success",
                &r.head_sha,
                format!("{wf} #{} succeeded: {title}", r.run_number),
                &r.updated_at,
                detail,
            )),
            (Some("completed"), Some(c @ ("failure" | "timed_out" | "startup_failure"))) => events
                .push(gh_event(
                    format!("gh:run:{}:{}:{c}", r.id, r.run_attempt),
                    "workflow.failed",
                    &repo,
                    &branch,
                    "error",
                    &r.head_sha,
                    format!("{wf} #{} {c}: {title}", r.run_number),
                    &r.updated_at,
                    detail,
                )),
            (Some("completed"), Some(c)) => events.push(gh_event(
                format!("gh:run:{}:{}:{c}", r.id, r.run_attempt),
                "workflow.completed",
                &repo,
                &branch,
                "info",
                &r.head_sha,
                format!("{wf} #{} {c}", r.run_number),
                &r.updated_at,
                detail,
            )),
            (Some(s), _) => events.push(gh_event(
                format!("gh:run:{}:{}:started", r.id, r.run_attempt),
                "build.started",
                &repo,
                &branch,
                "info",
                &r.head_sha,
                format!("{wf} #{} {s}: {title}", r.run_number),
                &r.created_at,
                detail,
            )),
            _ => {}
        }
    }
    for p in c.pulls(o, n, "all").await.e()?.into_iter().take(30) {
        let detail = serde_json::json!({"url": p.html_url, "number": p.number});
        events.push(gh_event(
            format!("gh:pr:{}:opened", p.number),
            "pr.opened",
            &repo,
            &p.head.branch,
            "info",
            &p.head.sha,
            format!("PR #{} opened: {}", p.number, p.title),
            &p.created_at,
            detail.clone(),
        ));
        if let Some(m) = &p.merged_at {
            events.push(gh_event(
                format!("gh:pr:{}:merged", p.number),
                "pr.merged",
                &repo,
                &p.base.branch,
                "success",
                &p.head.sha,
                format!("PR #{} merged: {}", p.number, p.title),
                m,
                detail,
            ));
        }
    }
    for r in c.releases(o, n).await.e()?.into_iter().take(10) {
        let detail = serde_json::json!({"url": r.html_url});
        events.push(gh_event(
            format!("gh:release:{}", r.id),
            "release.created",
            &repo,
            "",
            "success",
            &r.tag_name,
            format!(
                "Release {}{}",
                r.tag_name,
                if r.prerelease { " (pre-release)" } else { "" }
            ),
            r.published_at.as_deref().unwrap_or(&r.created_at),
            detail,
        ));
    }
    let key = format!("ghsync:{o}/{n}");
    let first = state
        .store
        .lock()
        .unwrap()
        .get_setting(&key)
        .ok()
        .flatten()
        .is_none();
    let mut added = 0;
    if first {
        let s = state.store.lock().unwrap();
        for ev in &events {
            if s.insert_event(ev).unwrap_or(false) {
                added += 1;
            }
        }
        let _ = s.set_setting(&key, &gitdrop_core::now_ms().to_string());
    } else {
        for ev in events {
            if crate::emit_event(&app, Some(std::path::PathBuf::from(&root)), ev).await {
                added += 1;
            }
        }
        let _ = state
            .store
            .lock()
            .unwrap()
            .set_setting(&key, &gitdrop_core::now_ms().to_string());
    }
    let _ = app.emit("gitdrop://events-synced", added);
    Ok(added)
}

#[cfg(test)]
mod tests {
    #[test]
    fn iso() {
        assert_eq!(super::parse_iso("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            super::parse_iso("2023-11-14T22:13:20Z"),
            Some(1_700_000_000_000)
        );
    }
}
