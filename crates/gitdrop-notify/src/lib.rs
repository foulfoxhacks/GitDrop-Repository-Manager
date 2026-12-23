// SPDX-License-Identifier: Apache-2.0
//! Event-driven notification engine: rules, adapters (Discord, Telegram,
//! custom HTTPS webhooks, native desktop), templating, retries with
//! exponential backoff, duplicate suppression and secret redaction.
//!
//! Secrets (webhook URLs, bot tokens, signing keys) are never stored in rules;
//! rules reference a *secret key* resolved at delivery time from the OS
//! credential vault through the [`Secrets`] trait.

pub mod automation;

use gitdrop_core::store::{DeliveryRecord, EventRecord};
use gitdrop_security::{mask_url, redact};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// All trigger kinds GitDrop can emit.
pub const TRIGGERS: &[(&str, &str)] = &[
    ("commit.created", "Commit created"),
    ("push.completed", "Push completed"),
    ("branch.created", "Branch created"),
    ("branch.deleted", "Branch deleted"),
    ("repo.initialized", "Repository initialized"),
    ("repo.cloned", "Repository cloned"),
    ("repo.published", "Repository published to GitHub"),
    ("release.created", "Release created"),
    ("build.started", "Build started"),
    ("build.succeeded", "Build succeeded"),
    ("build.failed", "Build failed"),
    ("workflow.succeeded", "Workflow succeeded (GitHub Actions)"),
    ("workflow.failed", "Workflow failed (GitHub Actions)"),
    ("pr.opened", "Pull request opened"),
    ("pr.merged", "Pull request merged"),
    ("deployment.completed", "Deployment completed"),
    ("health.warning", "Repository health warning"),
    ("test", "Test notification"),
];

#[derive(Debug, thiserror::Error)]
pub enum NotifyError {
    #[error("invalid destination: {0}")]
    InvalidDestination(String),
    #[error("missing secret '{0}' — set it in the notification rule")]
    MissingSecret(String),
    #[error("invalid rule: {0}")]
    InvalidRule(String),
}

impl Serialize for NotifyError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&redact(&self.to_string()))
    }
}

/// Resolves secret keys to values (OS keychain in the app; a map in tests).
pub trait Secrets: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
}

impl Secrets for std::collections::HashMap<String, String> {
    fn get(&self, key: &str) -> Option<String> {
        std::collections::HashMap::get(self, key).cloned()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Destination {
    /// Discord webhook; the URL is stored under `url_secret`.
    Discord { url_secret: String },
    /// Telegram bot; token stored under `token_secret`.
    #[serde(rename_all = "camelCase")]
    Telegram {
        token_secret: String,
        chat_id: String,
    },
    /// Custom HTTPS webhook. Optional HMAC-SHA256 signing secret.
    #[serde(rename_all = "camelCase")]
    Webhook {
        url_secret: String,
        signing_secret: Option<String>,
    },
    /// Native desktop notification (handled by the host app).
    Desktop,
}

impl Destination {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Discord { .. } => "discord",
            Self::Telegram { .. } => "telegram",
            Self::Webhook { .. } => "webhook",
            Self::Desktop => "desktop",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RetryPolicy {
    pub max_attempts: u32,
    pub base_delay_ms: u64,
    pub max_delay_ms: u64,
    pub timeout_ms: u64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 4,
            base_delay_ms: 1000,
            max_delay_ms: 30_000,
            timeout_ms: 10_000,
        }
    }
}

impl RetryPolicy {
    /// Exponential backoff: base * 2^(attempt-1), capped.
    pub fn delay(&self, attempt: u32) -> Duration {
        let ms = self
            .base_delay_ms
            .saturating_mul(1u64 << attempt.saturating_sub(1).min(16));
        Duration::from_millis(ms.min(self.max_delay_ms))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    /// Trigger kinds; `*` matches all.
    pub triggers: Vec<String>,
    /// Repository names; empty = all.
    #[serde(default)]
    pub repos: Vec<String>,
    /// Branch globs (`main`, `release/*`); empty = all.
    #[serde(default)]
    pub branches: Vec<String>,
    /// Only local / github events; empty = both.
    #[serde(default)]
    pub sources: Vec<String>,
    pub destination: Destination,
    /// Message template; `None` uses the default.
    #[serde(default)]
    pub template: Option<String>,
    #[serde(default)]
    pub retry: RetryPolicy,
}

impl Rule {
    pub fn validate(&self) -> Result<(), NotifyError> {
        if self.name.trim().is_empty() {
            return Err(NotifyError::InvalidRule("name is required".into()));
        }
        if self.triggers.is_empty() {
            return Err(NotifyError::InvalidRule(
                "select at least one trigger".into(),
            ));
        }
        for t in &self.triggers {
            if t != "*" && !TRIGGERS.iter().any(|(k, _)| k == t) {
                return Err(NotifyError::InvalidRule(format!("unknown trigger {t}")));
            }
        }
        if self.retry.max_attempts == 0
            || self.retry.max_attempts > 10
            || self.retry.timeout_ms > 60_000
        {
            return Err(NotifyError::InvalidRule(
                "retry policy out of range (1-10 attempts, timeout <= 60s)".into(),
            ));
        }
        if let Destination::Telegram { chat_id, .. } = &self.destination {
            if chat_id.trim().is_empty() {
                return Err(NotifyError::InvalidRule(
                    "Telegram chat ID is required".into(),
                ));
            }
        }
        Ok(())
    }

    pub fn matches(&self, e: &EventRecord) -> bool {
        self.enabled
            && (self.triggers.iter().any(|t| t == "*" || t == &e.kind) || e.kind == "test")
            && (self.repos.is_empty() || self.repos.iter().any(|r| r.eq_ignore_ascii_case(&e.repo)))
            && (self.branches.is_empty() || self.branches.iter().any(|b| glob(b, &e.branch)))
            && (self.sources.is_empty() || self.sources.iter().any(|s| s == &e.source))
    }
}

/// Minimal glob: `*` matches any sequence.
pub fn glob(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == text;
    }
    let mut pos = 0;
    for (i, p) in parts.iter().enumerate() {
        if p.is_empty() {
            continue;
        }
        if i == 0 {
            if !text.starts_with(p) {
                return false;
            }
            pos = p.len();
        } else if i == parts.len() - 1 {
            return text.len() >= pos + p.len() && text[pos..].ends_with(p);
        } else {
            match text[pos..].find(p) {
                Some(idx) => pos += idx + p.len(),
                None => return false,
            }
        }
    }
    true
}

pub const DEFAULT_TEMPLATE: &str =
    "{{emoji}} **{{title}}** — {{repo}}{{branch_suffix}}\n{{message}}";

fn emoji(status: &str) -> &'static str {
    match status {
        "success" => "✅",
        "error" => "❌",
        "warning" => "⚠️",
        _ => "🔔",
    }
}

fn title_for(kind: &str) -> String {
    TRIGGERS
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, t)| t.to_string())
        .unwrap_or_else(|| kind.to_string())
}

/// Render a template. Variables: `{{kind}} {{title}} {{repo}} {{branch}}
/// {{branch_suffix}} {{message}} {{status}} {{emoji}} {{ref}} {{short_ref}}
/// {{source}} {{event_id}} {{time}}`. Output is redacted.
pub fn render(template: &str, e: &EventRecord) -> String {
    let short_ref: String = e.ref_id.chars().take(7).collect();
    let time = format_time(e.ts);
    let branch_suffix = if e.branch.is_empty() {
        String::new()
    } else {
        format!(" ({})", e.branch)
    };
    let out = template
        .replace("{{kind}}", &e.kind)
        .replace("{{title}}", &title_for(&e.kind))
        .replace("{{repo}}", &e.repo)
        .replace("{{branch_suffix}}", &branch_suffix)
        .replace("{{branch}}", &e.branch)
        .replace("{{message}}", &e.message)
        .replace("{{status}}", &e.status)
        .replace("{{emoji}}", emoji(&e.status))
        .replace("{{short_ref}}", &short_ref)
        .replace("{{ref}}", &e.ref_id)
        .replace("{{source}}", &e.source)
        .replace("{{event_id}}", &e.id)
        .replace("{{time}}", &time);
    redact(&out).chars().take(1900).collect()
}

/// ISO-8601 UTC from unix milliseconds (no chrono dependency).
pub fn format_time(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // Civil-from-days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

/// A fully-built HTTP request for a destination.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prepared {
    /// Real URL (never serialized to the UI; see `display_url`).
    #[serde(skip)]
    pub url: String,
    pub display_url: String,
    pub body: serde_json::Value,
    #[serde(skip)]
    pub headers: Vec<(String, String)>,
    /// Plain text (used for desktop notifications).
    pub text: String,
}

fn validate_https(url: &str) -> Result<(), NotifyError> {
    let local = url.starts_with("http://127.0.0.1")
        || url.starts_with("http://localhost")
        || url.starts_with("http://[::1]");
    if !(url.starts_with("https://") || local) || url.contains(char::is_whitespace) {
        return Err(NotifyError::InvalidDestination(
            "webhook URL must use https://".into(),
        ));
    }
    Ok(())
}

fn hmac_hex(secret: &str, body: &[u8]) -> String {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac accepts any key length");
    mac.update(body);
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Callback that shows a native desktop notification (title, body).
pub type DesktopNotifier = Arc<dyn Fn(&str, &str) + Send + Sync>;

pub struct Engine {
    http: reqwest::Client,
    telegram_api: String,
    allow_any_discord_host: bool,
    desktop: Option<DesktopNotifier>,
    recent: Mutex<(HashSet<String>, VecDeque<String>)>,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    pub fn new() -> Self {
        Self {
            http: reqwest::Client::builder()
                .user_agent(format!("GitDrop/{}", env!("CARGO_PKG_VERSION")))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("http client"),
            telegram_api: "https://api.telegram.org".into(),
            allow_any_discord_host: false,
            desktop: None,
            recent: Mutex::new((HashSet::new(), VecDeque::new())),
        }
    }

    /// For tests: point Telegram/Discord at a mock server.
    pub fn for_testing(base: &str) -> Self {
        let mut e = Self::new();
        e.telegram_api = base.trim_end_matches('/').into();
        e.allow_any_discord_host = true;
        e
    }

    pub fn with_desktop(mut self, f: DesktopNotifier) -> Self {
        self.desktop = Some(f);
        self
    }

    /// Build the request for `rule` and `event` without sending it.
    pub fn prepare(
        &self,
        rule: &Rule,
        e: &EventRecord,
        secrets: &dyn Secrets,
        delivery_id: &str,
    ) -> Result<Prepared, NotifyError> {
        let text = render(rule.template.as_deref().unwrap_or(DEFAULT_TEMPLATE), e);
        let need = |k: &str| {
            secrets
                .get(k)
                .filter(|v| !v.is_empty())
                .ok_or_else(|| NotifyError::MissingSecret(k.to_string()))
        };
        match &rule.destination {
            Destination::Discord { url_secret } => {
                let url = need(url_secret)?;
                let ok = url.starts_with("https://discord.com/api/webhooks/")
                    || url.starts_with("https://discordapp.com/api/webhooks/")
                    || url.starts_with("https://ptb.discord.com/api/webhooks/")
                    || url.starts_with("https://canary.discord.com/api/webhooks/")
                    || (self.allow_any_discord_host && url.starts_with("http://127.0.0.1"));
                if !ok {
                    return Err(NotifyError::InvalidDestination(
                        "not a Discord webhook URL".into(),
                    ));
                }
                let color = match e.status.as_str() {
                    "success" => 0x48C9B0,
                    "error" => 0xE36D78,
                    "warning" => 0xE7B968,
                    _ => 0x8B7BDA,
                };
                let body = serde_json::json!({
                    "username": "GitDrop",
                    "content": serde_json::Value::Null,
                    "allowed_mentions": { "parse": [] },
                    "embeds": [{
                        "title": format!("{} {}", emoji(&e.status), title_for(&e.kind)),
                        "description": text,
                        "color": color,
                        "timestamp": format_time(e.ts),
                        "fields": [
                            { "name": "Repository", "value": if e.repo.is_empty() { "—" } else { &e.repo }, "inline": true },
                            { "name": "Branch", "value": if e.branch.is_empty() { "—" } else { &e.branch }, "inline": true },
                        ],
                        "footer": { "text": format!("GitDrop · {} · {}", e.source, &e.id) }
                    }]
                });
                Ok(Prepared {
                    display_url: mask_url(&url),
                    url,
                    body,
                    headers: vec![],
                    text,
                })
            }
            Destination::Telegram {
                token_secret,
                chat_id,
            } => {
                let token = need(token_secret)?;
                if token.contains('/') || token.contains(char::is_whitespace) {
                    return Err(NotifyError::InvalidDestination(
                        "invalid Telegram bot token".into(),
                    ));
                }
                let url = format!("{}/bot{}/sendMessage", self.telegram_api, token);
                let body = serde_json::json!({ "chat_id": chat_id, "text": text.replace("**", ""), "disable_web_page_preview": true });
                Ok(Prepared {
                    display_url: format!("{}/bot[REDACTED]/sendMessage", self.telegram_api),
                    url,
                    body,
                    headers: vec![],
                    text,
                })
            }
            Destination::Webhook {
                url_secret,
                signing_secret,
            } => {
                let url = need(url_secret)?;
                validate_https(&url)?;
                let body = serde_json::json!({
                    "source": "gitdrop",
                    "version": 1,
                    "deliveryId": delivery_id,
                    "event": e,
                    "text": text,
                });
                let mut headers = vec![
                    ("X-GitDrop-Event".to_string(), e.kind.clone()),
                    ("X-GitDrop-Delivery".to_string(), delivery_id.to_string()),
                    (
                        "Idempotency-Key".to_string(),
                        format!("{}:{}", e.id, rule.id),
                    ),
                ];
                if let Some(key) = signing_secret {
                    let secret = need(key)?;
                    let raw = serde_json::to_vec(&body).unwrap_or_default();
                    headers.push((
                        "X-GitDrop-Signature-256".into(),
                        format!("sha256={}", hmac_hex(&secret, &raw)),
                    ));
                }
                Ok(Prepared {
                    display_url: mask_url(&url),
                    url,
                    body,
                    headers,
                    text,
                })
            }
            Destination::Desktop => Ok(Prepared {
                url: String::new(),
                display_url: "desktop".into(),
                body: serde_json::Value::Null,
                headers: vec![],
                text,
            }),
        }
    }

    fn seen(&self, key: &str) -> bool {
        let mut g = self.recent.lock().unwrap();
        if g.0.contains(key) {
            return true;
        }
        g.0.insert(key.to_string());
        g.1.push_back(key.to_string());
        if g.1.len() > 2000 {
            if let Some(old) = g.1.pop_front() {
                g.0.remove(&old);
            }
        }
        false
    }

    /// Deliver an event through a rule, with retries. Duplicate
    /// (event, rule) pairs in this process are suppressed. Returns the final
    /// delivery record (the caller persists it).
    pub async fn deliver(
        &self,
        rule: &Rule,
        e: &EventRecord,
        secrets: &dyn Secrets,
    ) -> DeliveryRecord {
        let id = uuid::Uuid::new_v4().to_string();
        let mut rec = DeliveryRecord {
            id: id.clone(),
            event_id: e.id.clone(),
            rule_id: rule.id.clone(),
            destination: rule.destination.label().into(),
            status: "pending".into(),
            attempts: 0,
            ts: gitdrop_core::now_ms(),
            response_code: None,
            error: String::new(),
            payload: String::new(),
        };
        if e.kind != "test" && self.seen(&format!("{}:{}", e.id, rule.id)) {
            rec.status = "duplicate".into();
            return rec;
        }
        let prepared = match self.prepare(rule, e, secrets, &id) {
            Ok(p) => p,
            Err(err) => {
                rec.status = "failed".into();
                rec.error = err.to_string();
                return rec;
            }
        };
        rec.payload = redact(&serde_json::to_string(&prepared.body).unwrap_or_default());
        if matches!(rule.destination, Destination::Desktop) {
            rec.attempts = 1;
            match &self.desktop {
                Some(f) => {
                    f(&title_for(&e.kind), &prepared.text.replace("**", ""));
                    rec.status = "delivered".into();
                }
                None => {
                    rec.status = "failed".into();
                    rec.error = "desktop notifications are not available in this context".into();
                }
            }
            return rec;
        }
        self.send_with_retry(&rule.retry, &prepared, &mut rec).await;
        rec
    }

    /// Re-send a previously failed delivery.
    pub async fn retry(
        &self,
        rule: &Rule,
        e: &EventRecord,
        secrets: &dyn Secrets,
    ) -> DeliveryRecord {
        let mut tmp = e.clone();
        // Bypass in-process dedupe for an explicit user retry.
        tmp.kind = if e.kind == "test" {
            "test".into()
        } else {
            e.kind.clone()
        };
        if let Ok(mut g) = self.recent.lock() {
            g.0.remove(&format!("{}:{}", e.id, rule.id));
        }
        self.deliver(rule, &tmp, secrets).await
    }

    async fn send_with_retry(&self, policy: &RetryPolicy, p: &Prepared, rec: &mut DeliveryRecord) {
        let max = policy.max_attempts.clamp(1, 10);
        for attempt in 1..=max {
            rec.attempts = attempt;
            let mut req = self
                .http
                .post(&p.url)
                .timeout(Duration::from_millis(policy.timeout_ms.clamp(1000, 60_000)))
                .json(&p.body);
            for (k, v) in &p.headers {
                req = req.header(k, v);
            }
            let mut wait = policy.delay(attempt);
            match req.send().await {
                Ok(resp) => {
                    let code = resp.status().as_u16();
                    rec.response_code = Some(code);
                    if resp.status().is_success() {
                        rec.status = "delivered".into();
                        rec.error.clear();
                        return;
                    }
                    let retry_after = resp
                        .headers()
                        .get("retry-after")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.parse::<f64>().ok());
                    let body: String = resp
                        .text()
                        .await
                        .unwrap_or_default()
                        .chars()
                        .take(300)
                        .collect();
                    rec.error = redact(&format!("HTTP {code}: {body}"));
                    let retryable = code == 429 || code >= 500;
                    if !retryable {
                        rec.status = "failed".into();
                        return;
                    }
                    if let Some(s) = retry_after {
                        wait =
                            Duration::from_millis(((s * 1000.0) as u64).min(policy.max_delay_ms));
                    }
                }
                Err(err) => {
                    rec.response_code = None;
                    rec.error = redact(&format!("network error: {}", err.without_url()));
                }
            }
            if attempt < max {
                tokio::time::sleep(wait).await;
            }
        }
        rec.status = "failed".into();
    }
}

/// Rules matching an event.
pub fn matching<'a>(rules: &'a [Rule], e: &EventRecord) -> Vec<&'a Rule> {
    rules.iter().filter(|r| r.matches(e)).collect()
}

/// Verify a GitHub/GitDrop style `sha256=<hex>` signature in constant time.
pub fn verify_signature(secret: &str, body: &[u8], header: &str) -> bool {
    let Some(hex) = header.strip_prefix("sha256=") else {
        return false;
    };
    let expected = hmac_hex(secret, body);
    expected.len() == hex.len()
        && expected
            .bytes()
            .zip(hex.bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

/// Build a sample event (for previews and test sends).
pub fn sample_event(kind: &str, repo: &str, branch: &str) -> EventRecord {
    EventRecord {
        id: format!("test-{}", uuid::Uuid::new_v4().simple()),
        ts: gitdrop_core::now_ms(),
        kind: kind.into(),
        repo: repo.into(),
        branch: branch.into(),
        source: "local".into(),
        status: if kind.ends_with("failed") {
            "error".into()
        } else {
            "success".into()
        },
        ref_id: "0123456789abcdef0123456789abcdef01234567".into(),
        message: "This is a test notification from GitDrop.".into(),
        detail: "{}".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn rule(dest: Destination) -> Rule {
        Rule {
            id: "r1".into(),
            name: "n".into(),
            enabled: true,
            triggers: vec!["push.completed".into()],
            repos: vec![],
            branches: vec!["main".into(), "release/*".into()],
            sources: vec![],
            destination: dest,
            template: None,
            retry: RetryPolicy {
                max_attempts: 3,
                base_delay_ms: 10,
                max_delay_ms: 50,
                timeout_ms: 2000,
            },
        }
    }

    #[test]
    fn globbing() {
        assert!(glob("release/*", "release/1.0"));
        assert!(glob("*", "x"));
        assert!(glob("feat-*-wip", "feat-a-wip"));
        assert!(!glob("main", "mainline"));
        assert!(!glob("release/*", "main"));
    }

    #[test]
    fn rule_matching() {
        let r = rule(Destination::Desktop);
        let mut e = sample_event("push.completed", "repo", "main");
        assert!(r.matches(&e));
        e.branch = "release/2".into();
        assert!(r.matches(&e));
        e.branch = "dev".into();
        assert!(!r.matches(&e));
        e.branch = "main".into();
        e.kind = "commit.created".into();
        assert!(!r.matches(&e));
        let mut r2 = r.clone();
        r2.enabled = false;
        assert!(!r2.matches(&sample_event("push.completed", "repo", "main")));
    }

    #[test]
    fn validation() {
        let mut r = rule(Destination::Desktop);
        assert!(r.validate().is_ok());
        r.triggers = vec!["nope".into()];
        assert!(r.validate().is_err());
        r.triggers = vec![];
        assert!(r.validate().is_err());
    }

    #[test]
    fn templates_and_redaction() {
        let mut e = sample_event("push.completed", "gitdrop", "main");
        e.message = "pushed with token ghp_abcdefghijklmnopqrstuvwxyz0123456789AB".into();
        let s = render(
            "{{emoji}} {{title}} {{repo}}@{{branch}} {{short_ref}} {{message}}",
            &e,
        );
        assert!(s.starts_with("✅ Push completed gitdrop@main 0123456"));
        assert!(!s.contains("ghp_"));
    }

    #[test]
    fn time_format() {
        assert_eq!(format_time(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_time(1_700_000_000_000), "2023-11-14T22:13:20Z");
    }

    #[test]
    fn discord_payload_and_url_validation() {
        let eng = Engine::new();
        let r = rule(Destination::Discord {
            url_secret: "d".into(),
        });
        let e = sample_event("push.completed", "repo", "main");
        let mut s = HashMap::new();
        assert!(matches!(
            eng.prepare(&r, &e, &s, "x"),
            Err(NotifyError::MissingSecret(_))
        ));
        s.insert(
            "d".to_string(),
            "https://evil.example/api/webhooks/1/x".to_string(),
        );
        assert!(eng.prepare(&r, &e, &s, "x").is_err());
        s.insert(
            "d".to_string(),
            "https://discord.com/api/webhooks/1/abc".to_string(),
        );
        let p = eng.prepare(&r, &e, &s, "x").unwrap();
        assert_eq!(p.display_url, "https://discord.com/…");
        assert_eq!(p.body["allowed_mentions"]["parse"], serde_json::json!([]));
        assert!(
            !serde_json::to_string(&p).unwrap().contains("abc"),
            "secret never serialized"
        );
    }

    #[test]
    fn webhook_signature() {
        let eng = Engine::new();
        let r = rule(Destination::Webhook {
            url_secret: "u".into(),
            signing_secret: Some("k".into()),
        });
        let mut s = HashMap::new();
        s.insert("u".to_string(), "http://insecure.example/hook".to_string());
        s.insert("k".to_string(), "shh".to_string());
        let e = sample_event("push.completed", "repo", "main");
        assert!(eng.prepare(&r, &e, &s, "d").is_err(), "http rejected");
        s.insert("u".to_string(), "https://hooks.example/x".to_string());
        let p = eng.prepare(&r, &e, &s, "d").unwrap();
        let sig = &p
            .headers
            .iter()
            .find(|(k, _)| k == "X-GitDrop-Signature-256")
            .unwrap()
            .1;
        assert!(verify_signature(
            "shh",
            &serde_json::to_vec(&p.body).unwrap(),
            sig
        ));
        assert!(!verify_signature(
            "wrong",
            &serde_json::to_vec(&p.body).unwrap(),
            sig
        ));
    }

    #[test]
    fn backoff() {
        let p = RetryPolicy {
            max_attempts: 5,
            base_delay_ms: 100,
            max_delay_ms: 350,
            timeout_ms: 1000,
        };
        assert_eq!(p.delay(1).as_millis(), 100);
        assert_eq!(p.delay(2).as_millis(), 200);
        assert_eq!(p.delay(3).as_millis(), 350);
    }
}
