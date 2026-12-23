// SPDX-License-Identifier: Apache-2.0
//! App settings, workspaces, health, publishing, notifications, automation,
//! the task runner and release helpers.

use crate::{emit_event, git, local_event, ws, AppState, Res, E};
use gitdrop_app::publish::{self, PublishOptions, PublishPlan, PublishResult};
use gitdrop_core::store::{DeliveryRecord, EventFilter, EventRecord, RecentWorkspace};
use gitdrop_notify::automation::{self, ActionHost, BoxFut, Execution, Workflow};
use gitdrop_notify::{Prepared, Rule};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::io::{AsyncBufReadExt, BufReader};

// ---------------------------------------------------------------------------
// App & settings
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: &'static str,
    data_dir: String,
    os: &'static str,
}

#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        data_dir: gitdrop_app::data_dir().display().to_string(),
        os: std::env::consts::OS,
    }
}

/// Settings exposed to the UI (only `ui.*`, `github.clientId`, `editor.*`).
#[tauri::command]
pub fn settings_get(state: State<'_, AppState>) -> Res<HashMap<String, String>> {
    let all = state.store.lock().unwrap().all_settings().e()?;
    Ok(all
        .into_iter()
        .filter(|(k, _)| k.starts_with("ui.") || k.starts_with("editor.") || k == "github.clientId")
        .collect())
}

#[tauri::command]
pub fn setting_set(state: State<'_, AppState>, key: String, value: String) -> Res<()> {
    if !(key.starts_with("ui.") || key.starts_with("editor.") || key == "github.clientId") {
        return Err(format!("setting '{key}' cannot be changed from the UI"));
    }
    if key == "github.clientId"
        && !value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
    {
        return Err("invalid client ID".into());
    }
    state.store.lock().unwrap().set_setting(&key, &value).e()
}

#[tauri::command]
pub fn recent_workspaces(state: State<'_, AppState>) -> Res<Vec<RecentWorkspace>> {
    let list = state.store.lock().unwrap().recent_workspaces(30).e()?;
    Ok(list
        .into_iter()
        .filter(|w| Path::new(&w.path).is_dir())
        .collect())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceInfo {
    root: String,
    name: String,
    is_repo: bool,
    /// When the opened folder is inside a repository, its top level.
    repo_root: Option<String>,
    project: gitdrop_core::project::ProjectInfo,
}

#[tauri::command]
pub async fn workspace_open(state: State<'_, AppState>, path: String) -> Res<WorkspaceInfo> {
    let w = ws(&path)?;
    let root = w.root().to_path_buf();
    let r2 = root.clone();
    let (repo_root, project) = tokio::task::spawn_blocking(move || {
        (
            gitdrop_git::Git::new(&r2).toplevel(),
            gitdrop_core::project::detect(&r2),
        )
    })
    .await
    .e()?;
    let name = gitdrop_app::repo_name(&root);
    state
        .store
        .lock()
        .unwrap()
        .touch_workspace(&root.display().to_string(), &name, gitdrop_core::now_ms())
        .e()?;
    Ok(WorkspaceInfo {
        root: root.display().to_string(),
        name,
        is_repo: repo_root.is_some(),
        repo_root: repo_root.map(|p| p.display().to_string()),
        project,
    })
}

#[tauri::command]
pub fn workspace_pin(state: State<'_, AppState>, path: String, pinned: bool) -> Res<()> {
    state
        .store
        .lock()
        .unwrap()
        .set_workspace_pinned(&path, pinned)
        .e()
}

#[tauri::command]
pub fn workspace_forget(state: State<'_, AppState>, path: String) -> Res<()> {
    state.store.lock().unwrap().forget_workspace(&path).e()
}

// ---------------------------------------------------------------------------
// Events
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn events_list(state: State<'_, AppState>, filter: EventFilter) -> Res<Vec<EventRecord>> {
    state.store.lock().unwrap().list_events(&filter).e()
}

#[tauri::command]
pub fn events_clear(state: State<'_, AppState>, confirmed: bool) -> Res<usize> {
    if !confirmed {
        return Err("clearing the timeline requires confirmation".into());
    }
    state.store.lock().unwrap().clear_events().e()
}

// ---------------------------------------------------------------------------
// Health & project
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn health_report(root: String) -> Res<gitdrop_git::health::HealthReport> {
    let w = ws(&root)?;
    let r = w.root().to_path_buf();
    tokio::task::spawn_blocking(move || gitdrop_git::health::diagnose(&r))
        .await
        .e()
}

#[tauri::command]
pub async fn project_info(root: String) -> Res<gitdrop_core::project::ProjectInfo> {
    let w = ws(&root)?;
    Ok(gitdrop_core::project::detect(w.root()))
}

/// One-click repairs. Never overwrites existing files.
#[tauri::command]
pub async fn health_fix(root: String, action: String, license: Option<String>) -> Res<String> {
    let w = ws(&root)?;
    let r = w.root().to_path_buf();
    let create = |name: &str, content: &str| -> Res<String> {
        let p = r.join(name);
        if p.exists() {
            return Err(format!("{name} already exists"));
        }
        std::fs::write(&p, content).e()?;
        Ok(format!("Created {name}"))
    };
    match action.as_str() {
        "add-gitignore" => {
            let info = gitdrop_core::project::detect(&r);
            create(
                ".gitignore",
                &gitdrop_core::project::gitignore_template(&info.kinds),
            )
        }
        "add-readme" => {
            let name = gitdrop_app::repo_name(&r);
            create("README.md", &format!("# {name}\n\nDescribe what {name} does, how to install it and how to use it.\n\n## Getting started\n\n```\n# installation steps\n```\n\n## License\n\nSee [LICENSE](LICENSE).\n"))
        }
        "add-license" => {
            let key = license.unwrap_or_else(|| "mit".into());
            if !key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
            {
                return Err("invalid license key".into());
            }
            #[derive(Deserialize)]
            struct L {
                body: String,
            }
            let l: L = gitdrop_github::Client::new(None)
                .get(&format!("/licenses/{key}"))
                .await
                .e()?;
            let id = gitdrop_git::Git::new(&r).identity();
            let who = id
                .name
                .or(id.global_name)
                .unwrap_or_else(|| "the authors".into());
            let year = gitdrop_notify::format_time(gitdrop_core::now_ms())[..4].to_string();
            let body = l
                .body
                .replace("[year]", &year)
                .replace("[yyyy]", &year)
                .replace("[fullname]", &who)
                .replace("[name of copyright owner]", &who);
            create("LICENSE", &body)
        }
        other => Err(format!("unknown repair action '{other}'")),
    }
}

// ---------------------------------------------------------------------------
// Publish
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn publish_plan(path: String) -> Res<PublishPlan> {
    let w = ws(&path)?;
    let r = w.root().to_path_buf();
    tokio::task::spawn_blocking(move || publish::plan(&r).e())
        .await
        .e()?
}

#[derive(Serialize, Clone)]
struct Progress {
    step: String,
    message: String,
}

#[tauri::command]
pub async fn publish_execute(
    app: AppHandle,
    state: State<'_, AppState>,
    options: PublishOptions,
) -> Res<PublishResult> {
    let w = ws(&options.path)?;
    let mut opts = options;
    opts.path = w.root().display().to_string();
    let token = state
        .token()
        .ok_or("Sign in to GitHub first (Settings → Accounts).")?;
    let provider = publish::GitHubProvider(
        gitdrop_github::Client::new(Some(token.clone())),
        Some(token),
    );
    let a2 = app.clone();
    let progress = move |step: &str, msg: &str| {
        let _ = a2.emit(
            "publish://progress",
            Progress {
                step: step.into(),
                message: msg.into(),
            },
        );
    };
    let res = publish::execute(&opts, &provider, &progress).await.e()?;
    let top = PathBuf::from(&opts.path);
    emit_event(
        &app,
        Some(top.clone()),
        local_event(
            "repo.published",
            &top,
            &res.branch,
            "success",
            &res.commit,
            &format!("Published to {}", res.html_url),
        ),
    )
    .await;
    emit_event(
        &app,
        Some(top.clone()),
        local_event(
            "push.completed",
            &top,
            &res.branch,
            "success",
            &res.commit,
            &format!("Pushed {} to {}", res.branch, res.remote_name),
        ),
    )
    .await;
    Ok(res)
}

// ---------------------------------------------------------------------------
// Notifications
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct Trigger {
    id: &'static str,
    label: &'static str,
}

#[tauri::command]
pub fn notify_triggers() -> Vec<Trigger> {
    gitdrop_notify::TRIGGERS
        .iter()
        .map(|(id, label)| Trigger { id, label })
        .collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleView {
    rule: Rule,
    /// Which secret keys of this rule have a value in the vault.
    secrets_set: Vec<String>,
}

fn secret_keys(rule: &Rule) -> Vec<String> {
    use gitdrop_notify::Destination::*;
    match &rule.destination {
        Discord { url_secret } => vec![url_secret.clone()],
        Telegram { token_secret, .. } => vec![token_secret.clone()],
        Webhook {
            url_secret,
            signing_secret,
        } => {
            let mut v = vec![url_secret.clone()];
            v.extend(signing_secret.clone());
            v
        }
        Desktop => vec![],
    }
}

#[tauri::command]
pub async fn rules_list(state: State<'_, AppState>) -> Res<Vec<RuleView>> {
    let rules = gitdrop_app::load_rules(&state.store.lock().unwrap());
    Ok(rules
        .into_iter()
        .map(|rule| {
            let secrets_set = secret_keys(&rule)
                .into_iter()
                .filter(|k| {
                    gitdrop_github::auth::load_secret(k)
                        .ok()
                        .flatten()
                        .is_some()
                })
                .collect();
            RuleView { rule, secrets_set }
        })
        .collect())
}

/// Save a rule. Secret values go to the OS vault under `rule:<id>:*` keys;
/// an empty value keeps the existing secret.
#[tauri::command]
pub fn rule_save(
    state: State<'_, AppState>,
    rule: Rule,
    secrets: HashMap<String, String>,
) -> Res<()> {
    rule.validate().e()?;
    let prefix = format!("rule:{}:", rule.id);
    let keys = secret_keys(&rule);
    if keys.iter().any(|k| !k.starts_with(&prefix)) {
        return Err("invalid secret key for this rule".into());
    }
    for (k, v) in secrets {
        if !keys.contains(&k) {
            return Err(format!("unexpected secret '{k}'"));
        }
        if !v.trim().is_empty() {
            gitdrop_github::auth::save_secret(&k, v.trim()).e()?;
        }
    }
    let json = serde_json::to_string(&rule).e()?;
    state
        .store
        .lock()
        .unwrap()
        .upsert_rule(&rule.id, &json, gitdrop_core::now_ms())
        .e()
}

#[tauri::command]
pub fn rule_delete(state: State<'_, AppState>, id: String) -> Res<()> {
    let rules = gitdrop_app::load_rules(&state.store.lock().unwrap());
    if let Some(r) = rules.iter().find(|r| r.id == id) {
        for k in secret_keys(r) {
            let _ = gitdrop_github::auth::delete_secret(&k);
        }
    }
    state.store.lock().unwrap().delete_rule(&id).e()
}

/// Payload preview with a sample event; URLs are masked, secrets never returned.
#[tauri::command]
pub fn rule_preview(state: State<'_, AppState>, rule: Rule, kind: String) -> Res<Prepared> {
    let ev = gitdrop_notify::sample_event(&kind, "my-repo", "main");
    state
        .engine
        .prepare(&rule, &ev, &gitdrop_app::KeyringSecrets, "preview")
        .e()
}

/// Send a real test message through a saved rule (explicit user action).
#[tauri::command]
pub async fn rule_test(state: State<'_, AppState>, id: String) -> Res<DeliveryRecord> {
    let rule = gitdrop_app::load_rules(&state.store.lock().unwrap())
        .into_iter()
        .find(|r| r.id == id)
        .ok_or("rule not found")?;
    let ev = gitdrop_notify::sample_event("test", "gitdrop", "main");
    state.store.lock().unwrap().insert_event(&ev).e()?;
    let d = state
        .engine
        .deliver(&rule, &ev, &gitdrop_app::KeyringSecrets)
        .await;
    state.store.lock().unwrap().upsert_delivery(&d).e()?;
    Ok(d)
}

#[tauri::command]
pub fn deliveries_list(state: State<'_, AppState>, limit: u32) -> Res<Vec<DeliveryRecord>> {
    state
        .store
        .lock()
        .unwrap()
        .list_deliveries(limit.min(1000))
        .e()
}

#[tauri::command]
pub async fn delivery_retry(state: State<'_, AppState>, id: String) -> Res<DeliveryRecord> {
    let (d, rules, ev) = {
        let s = state.store.lock().unwrap();
        let d = s.get_delivery(&id).e()?.ok_or("delivery not found")?;
        let ev = s
            .get_event(&d.event_id)
            .e()?
            .ok_or("the original event is no longer available")?;
        (d, gitdrop_app::load_rules(&s), ev)
    };
    let rule = rules
        .into_iter()
        .find(|r| r.id == d.rule_id)
        .ok_or("the rule was deleted")?;
    let nd = state
        .engine
        .retry(&rule, &ev, &gitdrop_app::KeyringSecrets)
        .await;
    state.store.lock().unwrap().upsert_delivery(&nd).e()?;
    Ok(nd)
}

// ---------------------------------------------------------------------------
// Automation
// ---------------------------------------------------------------------------

fn load_workflows(state: &AppState) -> Vec<Workflow> {
    state
        .store
        .lock()
        .unwrap()
        .list_workflows()
        .unwrap_or_default()
        .iter()
        .filter_map(|j| serde_json::from_str(j).ok())
        .collect()
}

#[tauri::command]
pub fn workflows_list(state: State<'_, AppState>) -> Vec<Workflow> {
    load_workflows(&state)
}

#[tauri::command]
pub fn workflow_save(state: State<'_, AppState>, workflow: Workflow) -> Res<()> {
    automation::validate(&workflow)?;
    // Trust can only be granted, never smuggled in: keep the stored value
    // unless the user explicitly toggles it via `trusted` with confirmation.
    let json = serde_json::to_string(&workflow).e()?;
    state
        .store
        .lock()
        .unwrap()
        .upsert_workflow(&workflow.id, &json, gitdrop_core::now_ms())
        .e()
}

#[tauri::command]
pub fn workflow_delete(state: State<'_, AppState>, id: String) -> Res<()> {
    state.store.lock().unwrap().delete_workflow(&id).e()
}

/// Import JSON; the workflow is stored disabled and untrusted.
#[tauri::command]
pub fn workflow_import(state: State<'_, AppState>, json: String) -> Res<Workflow> {
    let mut w = Workflow::import(&json)?;
    if load_workflows(&state).iter().any(|x| x.id == w.id) {
        w.id = uuid::Uuid::new_v4().to_string();
    }
    state
        .store
        .lock()
        .unwrap()
        .upsert_workflow(
            &w.id,
            &serde_json::to_string(&w).e()?,
            gitdrop_core::now_ms(),
        )
        .e()?;
    Ok(w)
}

#[tauri::command]
pub fn workflow_export(state: State<'_, AppState>, id: String) -> Res<String> {
    load_workflows(&state)
        .into_iter()
        .find(|w| w.id == id)
        .map(|w| w.export())
        .ok_or_else(|| "workflow not found".into())
}

#[tauri::command]
pub fn workflow_example() -> Workflow {
    automation::example_workflow()
}

struct DesktopHost {
    app: AppHandle,
    root: PathBuf,
}

impl ActionHost for DesktopHost {
    fn action<'a>(
        &'a self,
        action: &'a str,
        config: &'a serde_json::Value,
        e: &'a EventRecord,
        trusted: bool,
    ) -> BoxFut<'a, Result<String, String>> {
        Box::pin(async move {
            let state = self.app.state::<AppState>();
            let root = self.root.display().to_string();
            let g = git(&state, &root)?;
            match action {
                "runTask" => {
                    if !trusted {
                        return Err("this workflow is not trusted yet — review it and mark it trusted before it may run tasks".into());
                    }
                    if !is_trusted_root(&state, &root) {
                        return Err(
                            "tasks in this repository have not been approved (Tasks → Trust)"
                                .into(),
                        );
                    }
                    let id = config.get("taskId").and_then(|v| v.as_str()).unwrap_or("");
                    let task = find_task(&state, &root, id)
                        .ok_or(format!("task '{id}' not found in this project"))?;
                    run_task_captured(&self.root, &task).await
                }
                "gitFetch" => {
                    tokio::task::spawn_blocking(move || g.fetch(None).map(|o| o.stderr).e())
                        .await
                        .e()?
                }
                "gitPull" => tokio::task::spawn_blocking(move || {
                    g.pull(gitdrop_git::PullMode::FastForwardOnly)
                        .map(|o| o.stdout)
                        .e()
                })
                .await
                .e()?,
                "gitPush" => tokio::task::spawn_blocking(move || {
                    let b = g.current_branch().ok_or("detached HEAD")?;
                    g.push("origin", &b, false).map(|o| o.stdout).e()
                })
                .await
                .e()?,
                "createTag" => {
                    let short: String = e.ref_id.chars().take(7).collect();
                    let name = config
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .replace("{{short_ref}}", &short);
                    tokio::task::spawn_blocking(move || {
                        g.create_tag(&name, Some(&name), None)
                            .map(|_| format!("created tag {name}"))
                            .e()
                    })
                    .await
                    .e()?
                }
                "healthCheck" => {
                    let r = self.root.clone();
                    let rep =
                        tokio::task::spawn_blocking(move || gitdrop_git::health::diagnose(&r))
                            .await
                            .e()?;
                    let errs: Vec<String> = rep
                        .diagnostics
                        .iter()
                        .filter(|d| d.severity == "error")
                        .map(|d| d.title.clone())
                        .collect();
                    if errs.is_empty() {
                        Ok(format!("health score {}", rep.score))
                    } else {
                        Err(errs.join("; "))
                    }
                }
                "log" => Ok(config
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()),
                other => Err(format!("unknown action {other}")),
            }
        })
    }

    fn notify<'a>(
        &'a self,
        rule_id: &'a str,
        e: &'a EventRecord,
    ) -> BoxFut<'a, Result<String, String>> {
        Box::pin(async move {
            let state = self.app.state::<AppState>();
            let rule = gitdrop_app::load_rules(&state.store.lock().unwrap())
                .into_iter()
                .find(|r| r.id == rule_id)
                .ok_or("notification rule not found")?;
            let d = state
                .engine
                .deliver(&rule, e, &gitdrop_app::KeyringSecrets)
                .await;
            let _ = state.store.lock().unwrap().upsert_delivery(&d);
            if d.status == "delivered" || d.status == "duplicate" {
                Ok(format!("{} via {}", d.status, d.destination))
            } else {
                Err(d.error)
            }
        })
    }

    fn approve<'a>(&'a self, prompt: &'a str) -> BoxFut<'a, Result<bool, String>> {
        Box::pin(async move {
            let state = self.app.state::<AppState>();
            let id = uuid::Uuid::new_v4().to_string();
            let (tx, rx) = tokio::sync::oneshot::channel();
            state.approvals.lock().unwrap().insert(id.clone(), tx);
            let _ = self.app.emit(
                "automation://approval",
                serde_json::json!({ "id": id, "prompt": prompt, "root": self.root }),
            );
            match tokio::time::timeout(std::time::Duration::from_secs(15 * 60), rx).await {
                Ok(Ok(v)) => Ok(v),
                _ => {
                    state.approvals.lock().unwrap().remove(&id);
                    Err("approval timed out".into())
                }
            }
        })
    }
}

async fn run_workflow(app: AppHandle, root: PathBuf, w: Workflow, ev: EventRecord) -> Execution {
    let state = app.state::<AppState>();
    let cancel = Arc::new(AtomicBool::new(false));
    let exec_key = uuid::Uuid::new_v4().to_string();
    state
        .cancels
        .lock()
        .unwrap()
        .insert(exec_key.clone(), cancel.clone());
    let _ = app.emit(
        "automation://started",
        serde_json::json!({ "key": exec_key, "workflow": w.name }),
    );
    let host = DesktopHost {
        app: app.clone(),
        root: root.clone(),
    };
    let mut ex = automation::execute(&w, &ev, &host, cancel).await;
    state.cancels.lock().unwrap().remove(&exec_key);
    ex.id = exec_key;
    let status = match ex.status.as_str() {
        "succeeded" => "success",
        "cancelled" => "warning",
        _ => "error",
    };
    let rec = EventRecord {
        id: format!("automation:{}", ex.id),
        ts: ex.ended,
        kind: "automation.run".into(),
        repo: gitdrop_app::repo_name(&root),
        branch: ev.branch.clone(),
        source: "local".into(),
        status: status.into(),
        ref_id: w.id.clone(),
        message: format!("Workflow '{}' {}", w.name, ex.status),
        detail: serde_json::to_string(&ex).unwrap_or_default(),
    };
    let _ = state.store.lock().unwrap().insert_event(&rec);
    let _ = app.emit("automation://finished", &ex);
    let _ = app.emit("gitdrop://event", &rec);
    ex
}

/// Start enabled workflows whose trigger matches `ev` (background).
pub fn trigger_workflows(app: AppHandle, root: PathBuf, ev: EventRecord) {
    if ev.kind.starts_with("automation.") {
        return;
    }
    let state = app.state::<AppState>();
    let matching: Vec<Workflow> = load_workflows(&state)
        .into_iter()
        .filter(|w| w.matches(&ev))
        .collect();
    for w in matching {
        let (a, r, e) = (app.clone(), root.clone(), ev.clone());
        tauri::async_runtime::spawn(async move {
            run_workflow(a, r, w, e).await;
        });
    }
}

#[tauri::command]
pub async fn workflow_run(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    root: String,
) -> Res<Execution> {
    let w = load_workflows(&state)
        .into_iter()
        .find(|w| w.id == id)
        .ok_or("workflow not found")?;
    let wsp = ws(&root)?;
    let top = wsp.root().to_path_buf();
    let g = git(&state, &root)?;
    let (branch, head) = tokio::task::spawn_blocking(move || {
        (
            g.current_branch().unwrap_or_default(),
            g.head_oid().unwrap_or_default(),
        )
    })
    .await
    .e()?;
    let ev = local_event(
        w.trigger
            .kinds
            .first()
            .map(|s| s.as_str())
            .unwrap_or("manual"),
        &top,
        &branch,
        "info",
        &head,
        "Manual run",
    );
    Ok(run_workflow(app, top, w, ev).await)
}

#[tauri::command]
pub fn workflow_cancel(state: State<'_, AppState>, key: Option<String>) -> Res<usize> {
    let map = state.cancels.lock().unwrap();
    let mut n = 0;
    for (k, flag) in map.iter() {
        if key.as_ref().map(|x| x == k).unwrap_or(true) {
            flag.store(true, Ordering::SeqCst);
            n += 1;
        }
    }
    Ok(n)
}

#[tauri::command]
pub fn approval_respond(state: State<'_, AppState>, id: String, approved: bool) -> Res<()> {
    let tx = state
        .approvals
        .lock()
        .unwrap()
        .remove(&id)
        .ok_or("this approval request is no longer pending")?;
    let _ = tx.send(approved);
    Ok(())
}

#[tauri::command]
pub fn executions_list(state: State<'_, AppState>) -> Res<Vec<Execution>> {
    let evs = state
        .store
        .lock()
        .unwrap()
        .list_events(&EventFilter {
            kind_prefix: Some("automation.".into()),
            limit: Some(100),
            ..Default::default()
        })
        .e()?;
    Ok(evs
        .iter()
        .filter_map(|e| serde_json::from_str(&e.detail).ok())
        .collect())
}

// ---------------------------------------------------------------------------
// Tasks
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TasksView {
    trusted: bool,
    detected: Vec<gitdrop_core::project::Task>,
    custom: Vec<gitdrop_core::project::Task>,
}

fn trusted_roots(state: &AppState) -> Vec<String> {
    state
        .store
        .lock()
        .unwrap()
        .get_setting("tasks.trusted")
        .ok()
        .flatten()
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default()
}

fn is_trusted_root(state: &AppState, root: &str) -> bool {
    let canon = ws(root)
        .map(|w| w.root().display().to_string())
        .unwrap_or_default();
    trusted_roots(state).contains(&canon)
}

fn custom_tasks(state: &AppState, root: &str) -> Vec<gitdrop_core::project::Task> {
    let canon = ws(root)
        .map(|w| w.root().display().to_string())
        .unwrap_or_default();
    state
        .store
        .lock()
        .unwrap()
        .get_setting(&format!("tasks.custom:{canon}"))
        .ok()
        .flatten()
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default()
}

fn find_task(state: &AppState, root: &str, id: &str) -> Option<gitdrop_core::project::Task> {
    let w = ws(root).ok()?;
    gitdrop_core::project::detect(w.root())
        .tasks
        .into_iter()
        .chain(custom_tasks(state, root))
        .find(|t| t.id == id)
}

#[tauri::command]
pub fn tasks_list(state: State<'_, AppState>, root: String) -> Res<TasksView> {
    let w = ws(&root)?;
    Ok(TasksView {
        trusted: is_trusted_root(&state, &root),
        detected: gitdrop_core::project::detect(w.root()).tasks,
        custom: custom_tasks(&state, &root),
    })
}

/// Approve (or revoke) running scripts from this repository.
#[tauri::command]
pub fn task_trust(state: State<'_, AppState>, root: String, trusted: bool) -> Res<()> {
    let canon = ws(&root)?.root().display().to_string();
    let mut list = trusted_roots(&state);
    list.retain(|r| r != &canon);
    if trusted {
        list.push(canon);
    }
    state
        .store
        .lock()
        .unwrap()
        .set_setting("tasks.trusted", &serde_json::to_string(&list).e()?)
        .e()
}

#[tauri::command]
pub fn task_custom_save(
    state: State<'_, AppState>,
    root: String,
    tasks: Vec<gitdrop_core::project::Task>,
) -> Res<()> {
    for t in &tasks {
        if t.program.trim().is_empty() || t.program.contains(['|', '&', ';', '>', '<']) {
            return Err(format!("invalid program for task '{}'", t.label));
        }
    }
    let canon = ws(&root)?.root().display().to_string();
    state
        .store
        .lock()
        .unwrap()
        .set_setting(
            &format!("tasks.custom:{canon}"),
            &serde_json::to_string(&tasks).e()?,
        )
        .e()
}

fn program_for(p: &str) -> String {
    if cfg!(windows) && matches!(p, "npm" | "pnpm" | "yarn" | "npx") {
        format!("{p}.cmd")
    } else {
        p.to_string()
    }
}

fn task_command(root: &Path, task: &gitdrop_core::project::Task) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(program_for(&task.program));
    cmd.args(&task.args)
        .current_dir(root)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .env("NO_COLOR", "1")
        .env("CARGO_TERM_COLOR", "never")
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

async fn run_task_captured(
    root: &Path,
    task: &gitdrop_core::project::Task,
) -> Result<String, String> {
    let out = task_command(root, task)
        .output()
        .await
        .map_err(|e| format!("could not start {}: {e}", task.program))?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    let tail: String = text
        .chars()
        .rev()
        .take(20_000)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if out.status.success() {
        Ok(tail)
    } else {
        Err(format!(
            "exit code {}\n{tail}",
            out.status.code().unwrap_or(-1)
        ))
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct TaskLine {
    run_id: String,
    stream: &'static str,
    line: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct TaskExit {
    run_id: String,
    code: Option<i32>,
    duration_ms: i64,
    cancelled: bool,
}

/// Run a detected or custom task with live output. Requires that the user
/// trusted this repository's scripts.
#[tauri::command]
pub async fn task_run(
    app: AppHandle,
    state: State<'_, AppState>,
    root: String,
    task_id: String,
) -> Res<String> {
    if !is_trusted_root(&state, &root) {
        return Err("Scripts from this repository have not been approved. Review package.json / Cargo.toml and choose 'Trust this repository' first.".into());
    }
    let task = find_task(&state, &root, &task_id).ok_or("task not found")?;
    let top = ws(&root)?.root().to_path_buf();
    let mut child = task_command(&top, &task)
        .spawn()
        .map_err(|e| format!("could not start {}: {e}", task.program))?;
    let run_id = uuid::Uuid::new_v4().to_string();
    if let Some(pid) = child.id() {
        state.tasks.lock().unwrap().insert(run_id.clone(), pid);
    }
    let started = gitdrop_core::now_ms();
    let is_build = matches!(task.group.as_str(), "build" | "test");
    if is_build {
        emit_event(
            &app,
            Some(top.clone()),
            local_event(
                "build.started",
                &top,
                "",
                "info",
                &task.id,
                &format!("{} started", task.label),
            ),
        )
        .await;
    }
    for (stream, reader) in [
        (
            "stdout",
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
        ),
        (
            "stderr",
            child
                .stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
        ),
    ] {
        if let Some(r) = reader {
            let (a, id) = (app.clone(), run_id.clone());
            tauri::async_runtime::spawn(async move {
                let mut lines = BufReader::new(r).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let _ = a.emit(
                        "task://output",
                        TaskLine {
                            run_id: id.clone(),
                            stream,
                            line: gitdrop_security::redact(&line),
                        },
                    );
                }
            });
        }
    }
    let (a, id) = (app.clone(), run_id.clone());
    tauri::async_runtime::spawn(async move {
        let status = child.wait().await;
        let state = a.state::<AppState>();
        let was_running = state.tasks.lock().unwrap().remove(&id).is_some();
        let code = status.ok().and_then(|s| s.code());
        let cancelled = !was_running;
        let _ = a.emit(
            "task://exit",
            TaskExit {
                run_id: id,
                code,
                duration_ms: gitdrop_core::now_ms() - started,
                cancelled,
            },
        );
        if is_build && !cancelled {
            let ok = code == Some(0);
            let kind = if ok {
                "build.succeeded"
            } else {
                "build.failed"
            };
            let msg = format!(
                "{} {} (exit {})",
                task.label,
                if ok { "succeeded" } else { "failed" },
                code.map(|c| c.to_string()).unwrap_or("?".into())
            );
            emit_event(
                &a,
                Some(top.clone()),
                local_event(
                    kind,
                    &top,
                    "",
                    if ok { "success" } else { "error" },
                    &task.id,
                    &msg,
                ),
            )
            .await;
        }
    });
    Ok(run_id)
}

/// Cancel a running task (kills the whole process tree).
#[tauri::command]
pub fn task_cancel(state: State<'_, AppState>, run_id: String) -> Res<()> {
    let pid = state
        .tasks
        .lock()
        .unwrap()
        .remove(&run_id)
        .ok_or("task is not running")?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(0x0800_0000)
            .output()
            .e()?;
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .output()
            .e()?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Releases
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangelogDraft {
    from: Option<String>,
    suggested_version: String,
    markdown: String,
    commit_count: usize,
}

fn bump(tag: Option<&str>, major: bool, minor: bool) -> String {
    let base = tag.unwrap_or("v0.0.0").trim_start_matches('v');
    let mut parts: Vec<u64> = base
        .split(['.', '-'])
        .take(3)
        .map(|p| p.parse().unwrap_or(0))
        .collect();
    parts.resize(3, 0);
    if major && parts[0] > 0 {
        parts = vec![parts[0] + 1, 0, 0];
    } else if major || minor {
        parts = vec![parts[0], parts[1] + 1, 0];
    } else {
        parts[2] += 1;
    }
    format!("v{}.{}.{}", parts[0], parts[1], parts[2])
}

/// Draft release notes from commits since the last tag (Conventional Commits).
#[tauri::command]
pub async fn changelog_draft(
    state: State<'_, AppState>,
    root: String,
    from: Option<String>,
) -> Res<ChangelogDraft> {
    let g = git(&state, &root)?;
    tokio::task::spawn_blocking(move || {
        let from = from.or_else(|| {
            g.tags()
                .ok()
                .and_then(|t| t.first().map(|t| t.name.clone()))
        });
        let range = from.as_ref().map(|f| format!("{f}..HEAD"));
        let commits = g.log(1000, 0, range.as_deref(), None).e()?;
        let mut groups: Vec<(&str, Vec<String>)> = vec![
            ("Breaking changes", vec![]),
            ("Features", vec![]),
            ("Bug fixes", vec![]),
            ("Performance", vec![]),
            ("Documentation", vec![]),
            ("Other changes", vec![]),
        ];
        let (mut major, mut minor) = (false, false);
        for c in &commits {
            let s = c.subject.trim();
            let (ty, rest) = match s.split_once(':') {
                Some((t, r)) if t.len() < 30 && !t.contains(' ') => {
                    (t.to_string(), r.trim().to_string())
                }
                _ => (String::new(), s.to_string()),
            };
            let breaking = ty.ends_with('!') || s.contains("BREAKING");
            let base = ty
                .trim_end_matches('!')
                .split('(')
                .next()
                .unwrap_or("")
                .to_string();
            let line = format!("- {rest} ({})", c.short);
            let idx = if breaking {
                major = true;
                0
            } else {
                match base.as_str() {
                    "feat" => {
                        minor = true;
                        1
                    }
                    "fix" => 2,
                    "perf" => 3,
                    "docs" => 4,
                    _ => 5,
                }
            };
            groups[idx].1.push(line);
        }
        let mut md = String::new();
        for (title, items) in groups.iter().filter(|(_, i)| !i.is_empty()) {
            md.push_str(&format!("## {title}\n\n{}\n\n", items.join("\n")));
        }
        if md.is_empty() {
            md = "No changes since the last release.\n".into();
        }
        Ok(ChangelogDraft {
            suggested_version: bump(from.as_deref(), major, minor),
            from,
            markdown: md.trim_end().to_string() + "\n",
            commit_count: commits.len(),
        })
    })
    .await
    .e()?
}

#[cfg(test)]
mod tests {
    #[test]
    fn semver_bump() {
        assert_eq!(super::bump(Some("v1.2.3"), false, false), "v1.2.4");
        assert_eq!(super::bump(Some("v1.2.3"), false, true), "v1.3.0");
        assert_eq!(super::bump(Some("v1.2.3"), true, false), "v2.0.0");
        assert_eq!(super::bump(Some("v0.4.1"), true, false), "v0.5.0");
        assert_eq!(super::bump(None, false, true), "v0.1.0");
    }
}
