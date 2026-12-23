// SPDX-License-Identifier: Apache-2.0
//! Shared application services used by both the desktop app and the CLI, so
//! both enforce exactly the same safety checks.

pub mod accounts;
pub mod publish;

use gitdrop_core::store::{EventRecord, Store};
use std::path::PathBuf;

/// Per-user data directory, e.g. `%APPDATA%\dev.foulfoxhacks.gitdrop`.
pub fn data_dir() -> PathBuf {
    if let Ok(p) = std::env::var("GITDROP_DATA_DIR") {
        return PathBuf::from(p);
    }
    #[cfg(windows)]
    {
        if let Ok(a) = std::env::var("APPDATA") {
            return PathBuf::from(a).join("dev.foulfoxhacks.gitdrop");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(h) = std::env::var("HOME") {
            return PathBuf::from(h).join("Library/Application Support/dev.foulfoxhacks.gitdrop");
        }
    }
    if let Ok(x) = std::env::var("XDG_DATA_HOME") {
        return PathBuf::from(x).join("gitdrop");
    }
    if let Ok(h) = std::env::var("HOME") {
        return PathBuf::from(h).join(".local/share/gitdrop");
    }
    PathBuf::from(".gitdrop")
}

pub fn open_store() -> gitdrop_core::Result<Store> {
    Store::open(&data_dir().join("gitdrop.db"))
}

/// Build a local event record.
pub fn local_event(
    kind: &str,
    repo: &str,
    branch: &str,
    status: &str,
    ref_id: &str,
    message: &str,
) -> EventRecord {
    EventRecord {
        id: uuid::Uuid::new_v4().to_string(),
        ts: gitdrop_core::now_ms(),
        kind: kind.into(),
        repo: repo.into(),
        branch: branch.into(),
        source: "local".into(),
        status: status.into(),
        ref_id: ref_id.into(),
        message: gitdrop_security::redact(message),
        detail: "{}".into(),
    }
}

/// Repository display name for a work-tree path (folder name).
pub fn repo_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Secrets resolver backed by the OS credential vault.
pub struct KeyringSecrets;

impl gitdrop_notify::Secrets for KeyringSecrets {
    fn get(&self, key: &str) -> Option<String> {
        gitdrop_github::auth::load_secret(key).ok().flatten()
    }
}

/// Load all notification rules from the store (invalid JSON is skipped).
pub fn load_rules(store: &Store) -> Vec<gitdrop_notify::Rule> {
    store
        .list_rules()
        .unwrap_or_default()
        .iter()
        .filter_map(|j| serde_json::from_str(j).ok())
        .collect()
}

/// Record an event and deliver it to matching rules. Returns whether the
/// event was new (not a duplicate) and the deliveries made.
pub async fn emit(
    store: &std::sync::Mutex<Store>,
    engine: &gitdrop_notify::Engine,
    event: EventRecord,
) -> (bool, Vec<gitdrop_core::store::DeliveryRecord>) {
    let (is_new, rules) = {
        let s = store.lock().unwrap();
        (s.insert_event(&event).unwrap_or(false), load_rules(&s))
    };
    if !is_new && event.kind != "test" {
        return (false, vec![]);
    }
    let mut out = Vec::new();
    for rule in gitdrop_notify::matching(&rules, &event) {
        if store
            .lock()
            .unwrap()
            .delivery_exists(&event.id, &rule.id)
            .unwrap_or(false)
        {
            continue;
        }
        let d = engine.deliver(rule, &event, &KeyringSecrets).await;
        if d.status != "duplicate" {
            let _ = store.lock().unwrap().upsert_delivery(&d);
        }
        out.push(d);
    }
    (is_new, out)
}
