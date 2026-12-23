// SPDX-License-Identifier: Apache-2.0
//! GitHub account bookkeeping. Logins are stored in SQLite; tokens only in
//! the OS credential vault.

use gitdrop_core::store::Store;
use gitdrop_github::{auth, Client, GhError, User};
use serde::{Deserialize, Serialize};

const KEY_ACCOUNTS: &str = "github.accounts";
const KEY_ACTIVE: &str = "github.active";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub login: String,
    pub name: Option<String>,
    pub avatar_url: String,
    pub html_url: String,
    /// `device-flow`, `gh-cli` or `token`.
    pub method: String,
}

pub fn list(store: &Store) -> Vec<Account> {
    store
        .get_setting(KEY_ACCOUNTS)
        .ok()
        .flatten()
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default()
}

pub fn active_login(store: &Store) -> Option<String> {
    let active = store.get_setting(KEY_ACTIVE).ok().flatten();
    let all = list(store);
    active
        .filter(|a| all.iter().any(|x| &x.login == a))
        .or_else(|| all.first().map(|a| a.login.clone()))
}

pub fn set_active(store: &Store, login: &str) -> gitdrop_core::Result<()> {
    store.set_setting(KEY_ACTIVE, login)
}

fn save_list(store: &Store, accounts: &[Account]) -> gitdrop_core::Result<()> {
    store.set_setting(KEY_ACCOUNTS, &serde_json::to_string(accounts)?)
}

/// Token for the active account: `GITDROP_GITHUB_TOKEN` env (CI/CLI use),
/// then the credential vault.
pub fn active_token(store: &Store) -> Option<String> {
    if let Ok(t) = std::env::var("GITDROP_GITHUB_TOKEN") {
        if !t.is_empty() {
            return Some(t);
        }
    }
    let login = active_login(store)?;
    auth::load_token(&login).ok().flatten()
}

pub fn client(store: &Store) -> Client {
    Client::new(active_token(store))
}

/// Verify a token, store it in the vault and register the account.
pub async fn add_with_token(
    store: &std::sync::Mutex<Store>,
    token: String,
    method: &str,
) -> Result<Account, GhError> {
    let user: User = Client::new(Some(token.clone())).user().await?;
    auth::save_token(&user.login, &token)?;
    let acct = Account {
        login: user.login.clone(),
        name: user.name,
        avatar_url: user.avatar_url,
        html_url: user.html_url,
        method: method.into(),
    };
    let s = store.lock().unwrap();
    let mut all = list(&s);
    all.retain(|a| a.login != acct.login);
    all.insert(0, acct.clone());
    save_list(&s, &all).map_err(|e| GhError::Other(e.to_string()))?;
    set_active(&s, &acct.login).map_err(|e| GhError::Other(e.to_string()))?;
    Ok(acct)
}

/// Remove an account and delete its token from the vault.
pub fn remove(store: &Store, login: &str) -> Result<(), GhError> {
    auth::delete_token(login)?;
    let mut all = list(store);
    all.retain(|a| a.login != login);
    save_list(store, &all).map_err(|e| GhError::Other(e.to_string()))?;
    Ok(())
}
