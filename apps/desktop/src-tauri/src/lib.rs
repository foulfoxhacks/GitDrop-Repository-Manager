// SPDX-License-Identifier: Apache-2.0
//! GitDrop desktop backend. Every command validates its inputs and routes
//! file access through `gitdrop_core::Workspace` (root confinement) and Git
//! access through `gitdrop_git::Git` (argument-separated, no shell).

mod c_fs;
mod c_gh;
mod c_git;
mod c_ops;

use gitdrop_core::store::{EventRecord, Store};
use gitdrop_core::Workspace;
use gitdrop_notify::Engine;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

pub type Res<T> = Result<T, String>;

pub trait E<T> {
    fn e(self) -> Res<T>;
}
impl<T, X: std::fmt::Display> E<T> for Result<T, X> {
    fn e(self) -> Res<T> {
        self.map_err(|x| gitdrop_security::redact(&x.to_string()))
    }
}

pub struct AppState {
    pub store: Arc<Mutex<Store>>,
    pub engine: Arc<Engine>,
    /// Running task processes by run id (pid for tree-kill).
    pub tasks: Mutex<HashMap<String, u32>>,
    /// Cancellation flags for automation executions.
    pub cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// Pending approval prompts.
    pub approvals: Mutex<HashMap<String, tokio::sync::oneshot::Sender<bool>>>,
}

impl AppState {
    pub fn token(&self) -> Option<String> {
        gitdrop_app::accounts::active_token(&self.store.lock().unwrap())
    }
    pub fn client(&self) -> gitdrop_github::Client {
        gitdrop_github::Client::new(self.token())
    }
}

/// Open a workspace rooted at `root` (must be an existing directory).
pub fn ws(root: &str) -> Res<Workspace> {
    Workspace::open(root).e()
}

/// Git handle for a workspace root, authenticated for github.com remotes.
pub fn git(state: &AppState, root: &str) -> Res<gitdrop_git::Git> {
    let w = ws(root)?;
    Ok(gitdrop_git::Git::new(w.root()).with_github_token(state.token()))
}

/// Record a local event, deliver notifications, notify the UI and start any
/// matching automation workflows.
pub async fn emit_event(app: &AppHandle, root: Option<PathBuf>, ev: EventRecord) -> bool {
    let state = app.state::<AppState>();
    let store = state.store.clone();
    let engine = state.engine.clone();
    let (is_new, deliveries) = gitdrop_app::emit(&store, &engine, ev.clone()).await;
    if !is_new {
        return false;
    }
    let _ = app.emit("gitdrop://event", &ev);
    if !deliveries.is_empty() {
        let _ = app.emit("gitdrop://deliveries", &deliveries);
    }
    if let Some(root) = root {
        c_ops::trigger_workflows(app.clone(), root, ev);
    }
    true
}

pub fn local_event(
    kind: &str,
    root: &std::path::Path,
    branch: &str,
    status: &str,
    ref_id: &str,
    msg: &str,
) -> EventRecord {
    gitdrop_app::local_event(
        kind,
        &gitdrop_app::repo_name(root),
        branch,
        status,
        ref_id,
        msg,
    )
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let store = gitdrop_app::open_store().map_err(|e| e.to_string())?;
            let handle = app.handle().clone();
            let engine = Engine::new().with_desktop(Arc::new(move |title: &str, body: &str| {
                let _ = handle
                    .notification()
                    .builder()
                    .title(title)
                    .body(body)
                    .show();
            }));
            app.manage(AppState {
                store: Arc::new(Mutex::new(store)),
                engine: Arc::new(engine),
                tasks: Mutex::new(HashMap::new()),
                cancels: Mutex::new(HashMap::new()),
                approvals: Mutex::new(HashMap::new()),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // app & settings
            c_ops::app_info,
            c_ops::settings_get,
            c_ops::setting_set,
            c_ops::recent_workspaces,
            c_ops::workspace_open,
            c_ops::workspace_pin,
            c_ops::workspace_forget,
            // files
            c_fs::fs_list,
            c_fs::fs_stat,
            c_fs::fs_create_file,
            c_fs::fs_create_dir,
            c_fs::fs_rename,
            c_fs::fs_move,
            c_fs::fs_copy,
            c_fs::fs_trash,
            c_fs::fs_read_text,
            c_fs::fs_write_text,
            c_fs::fs_data_url,
            c_fs::fs_search,
            c_fs::fs_import,
            c_fs::fs_reveal,
            c_fs::fs_open_external,
            c_fs::fs_abs_path,
            // git
            c_git::git_env,
            c_git::git_status,
            c_git::git_stage,
            c_git::git_unstage,
            c_git::git_stage_all,
            c_git::git_discard,
            c_git::git_commit,
            c_git::git_diff,
            c_git::git_log,
            c_git::git_show,
            c_git::git_show_file_diff,
            c_git::git_branches,
            c_git::git_create_branch,
            c_git::git_checkout,
            c_git::git_delete_branch,
            c_git::git_merge,
            c_git::git_merge_abort,
            c_git::git_resolve,
            c_git::git_remotes,
            c_git::git_add_remote,
            c_git::git_set_remote_url,
            c_git::git_remove_remote,
            c_git::git_fetch,
            c_git::git_pull,
            c_git::git_push,
            c_git::git_stashes,
            c_git::git_stash_push,
            c_git::git_stash_apply,
            c_git::git_stash_drop,
            c_git::git_tags,
            c_git::git_create_tag,
            c_git::git_push_tag,
            c_git::git_identity,
            c_git::git_set_identity,
            c_git::git_init,
            c_git::git_clone,
            c_git::git_lfs_track,
            c_git::git_file_info,
            // github
            c_gh::gh_accounts,
            c_gh::gh_set_active,
            c_gh::gh_device_start,
            c_gh::gh_device_poll,
            c_gh::gh_import_cli,
            c_gh::gh_sign_out,
            c_gh::gh_repos,
            c_gh::gh_search,
            c_gh::gh_slug,
            c_gh::gh_repo,
            c_gh::gh_contents,
            c_gh::gh_issues,
            c_gh::gh_pulls,
            c_gh::gh_reviews,
            c_gh::gh_protection,
            c_gh::gh_workflows,
            c_gh::gh_runs,
            c_gh::gh_jobs,
            c_gh::gh_job_log,
            c_gh::gh_rerun,
            c_gh::gh_cancel_run,
            c_gh::gh_dispatch,
            c_gh::gh_artifacts,
            c_gh::gh_releases,
            c_gh::gh_create_release,
            c_gh::gh_upload_asset,
            c_gh::gh_rate,
            c_gh::gh_sync_events,
            // ops
            c_ops::events_list,
            c_ops::events_clear,
            c_ops::health_report,
            c_ops::health_fix,
            c_ops::project_info,
            c_ops::publish_plan,
            c_ops::publish_execute,
            c_ops::notify_triggers,
            c_ops::rules_list,
            c_ops::rule_save,
            c_ops::rule_delete,
            c_ops::rule_preview,
            c_ops::rule_test,
            c_ops::deliveries_list,
            c_ops::delivery_retry,
            c_ops::workflows_list,
            c_ops::workflow_save,
            c_ops::workflow_delete,
            c_ops::workflow_import,
            c_ops::workflow_export,
            c_ops::workflow_example,
            c_ops::workflow_run,
            c_ops::workflow_cancel,
            c_ops::approval_respond,
            c_ops::executions_list,
            c_ops::tasks_list,
            c_ops::task_trust,
            c_ops::task_custom_save,
            c_ops::task_run,
            c_ops::task_cancel,
            c_ops::changelog_draft,
        ])
        .run(tauri::generate_context!())
        .expect("error while running GitDrop");
}
