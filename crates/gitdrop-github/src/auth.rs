// SPDX-License-Identifier: Apache-2.0
//! GitHub sign-in: OAuth device flow (no client secret), import from the
//! GitHub CLI, and OS credential-vault storage.

use crate::{GhError, Result};
use serde::{Deserialize, Serialize};

pub const KEYRING_SERVICE: &str = "dev.foulfoxhacks.gitdrop";

/// Least-privilege scope sets offered to the user.
pub fn scopes(private_repos: bool) -> &'static str {
    if private_repos {
        "repo workflow read:user"
    } else {
        "public_repo workflow read:user"
    }
}

/// OAuth App client ID: build-time `GITDROP_GITHUB_CLIENT_ID`, overridable at
/// runtime by the environment variable of the same name. Client IDs are
/// public identifiers; no secret is ever embedded.
pub fn default_client_id() -> Option<String> {
    std::env::var("GITDROP_GITHUB_CLIENT_ID")
        .ok()
        .or_else(|| option_env!("GITDROP_GITHUB_CLIENT_ID").map(String::from))
        .filter(|s| !s.trim().is_empty())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum PollResult {
    Pending,
    SlowDown { interval: u64 },
    Token { token: String, scope: String },
    Denied,
    Expired,
}

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(crate::user_agent())
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .expect("http client")
}

/// Step 1: request a device + user code.
pub async fn start_device_flow(web_base: &str, client_id: &str, scope: &str) -> Result<DeviceCode> {
    let resp = http()
        .post(format!("{web_base}/login/device/code"))
        .header("Accept", "application/json")
        .form(&[("client_id", client_id), ("scope", scope)])
        .send()
        .await?;
    let status = resp.status();
    let text = resp.text().await?;
    if !status.is_success() {
        return Err(GhError::Api {
            status: status.as_u16(),
            message: text.chars().take(200).collect(),
        });
    }
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
        if let Some(err) = v.get("error").and_then(|e| e.as_str()) {
            let hint = if err == "device_flow_disabled" {
                " (enable Device Flow in the OAuth App settings)"
            } else {
                ""
            };
            return Err(GhError::Other(format!(
                "GitHub device flow error: {err}{hint}"
            )));
        }
    }
    serde_json::from_str(&text)
        .map_err(|e| GhError::Other(format!("unexpected device-code response: {e}")))
}

/// Step 2: poll once for the token. Call every `interval` seconds.
pub async fn poll_device_flow(
    web_base: &str,
    client_id: &str,
    device_code: &str,
) -> Result<PollResult> {
    #[derive(Deserialize)]
    struct R {
        access_token: Option<String>,
        scope: Option<String>,
        error: Option<String>,
        interval: Option<u64>,
    }
    let resp = http()
        .post(format!("{web_base}/login/oauth/access_token"))
        .header("Accept", "application/json")
        .form(&[
            ("client_id", client_id),
            ("device_code", device_code),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ])
        .send()
        .await?;
    let r: R = resp.json().await?;
    if let Some(t) = r.access_token {
        return Ok(PollResult::Token {
            token: t,
            scope: r.scope.unwrap_or_default(),
        });
    }
    Ok(match r.error.as_deref() {
        Some("authorization_pending") => PollResult::Pending,
        Some("slow_down") => PollResult::SlowDown {
            interval: r.interval.unwrap_or(10),
        },
        Some("expired_token") => PollResult::Expired,
        Some("access_denied") => PollResult::Denied,
        Some(other) => return Err(GhError::Other(format!("GitHub sign-in failed: {other}"))),
        None => PollResult::Pending,
    })
}

/// Read a token from an existing GitHub CLI login (`gh auth token`).
pub fn gh_cli_token() -> Option<String> {
    let mut cmd = std::process::Command::new("gh");
    cmd.args(["auth", "token"])
        .stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    let t = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !t.is_empty()).then_some(t)
}

fn entry(login: &str) -> Result<keyring::Entry> {
    keyring::Entry::new(KEYRING_SERVICE, &format!("github:{login}"))
        .map_err(|e| GhError::Other(format!("credential vault unavailable: {e}")))
}

/// Store a token in the OS credential vault.
pub fn save_token(login: &str, token: &str) -> Result<()> {
    entry(login)?
        .set_password(token)
        .map_err(|e| GhError::Other(format!("could not save credentials: {e}")))
}

/// Load a token from the OS credential vault.
pub fn load_token(login: &str) -> Result<Option<String>> {
    match entry(login)?.get_password() {
        Ok(t) => Ok(Some(t)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(GhError::Other(format!("could not read credentials: {e}"))),
    }
}

/// Remove a token from the OS credential vault.
pub fn delete_token(login: &str) -> Result<()> {
    match entry(login)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(GhError::Other(format!("could not delete credentials: {e}"))),
    }
}

/// Generic secret storage (webhook URLs, bot tokens) under the same service.
pub fn save_secret(key: &str, value: &str) -> Result<()> {
    keyring::Entry::new(KEYRING_SERVICE, &format!("secret:{key}"))
        .and_then(|e| e.set_password(value))
        .map_err(|e| GhError::Other(format!("could not save secret: {e}")))
}

pub fn load_secret(key: &str) -> Result<Option<String>> {
    let e = keyring::Entry::new(KEYRING_SERVICE, &format!("secret:{key}"))
        .map_err(|e| GhError::Other(e.to_string()))?;
    match e.get_password() {
        Ok(t) => Ok(Some(t)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(GhError::Other(format!("could not read secret: {e}"))),
    }
}

pub fn delete_secret(key: &str) -> Result<()> {
    let e = keyring::Entry::new(KEYRING_SERVICE, &format!("secret:{key}"))
        .map_err(|e| GhError::Other(e.to_string()))?;
    match e.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(GhError::Other(e.to_string())),
    }
}
