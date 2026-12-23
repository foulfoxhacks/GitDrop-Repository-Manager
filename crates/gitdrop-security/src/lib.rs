// SPDX-License-Identifier: Apache-2.0
//! Secret detection and log redaction for GitDrop.
//!
//! The scanner is deliberately conservative: it flags well-known credential
//! formats and sensitive file names so the publish flow can exclude them by
//! default. It never transmits anything.

use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use std::path::Path;

/// Maximum file size the content scanner reads (bytes). Larger files are
/// skipped for content scanning but still checked by name.
pub const MAX_SCAN_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    /// Relative path of the file.
    pub path: String,
    /// 1-based line number; 0 for file-name findings.
    pub line: usize,
    /// Rule identifier, e.g. `github-token`.
    pub rule: &'static str,
    /// Human readable description.
    pub description: &'static str,
    /// Redacted excerpt that is safe to display.
    pub excerpt: String,
}

struct Rule {
    id: &'static str,
    description: &'static str,
    re: Regex,
}

static RULES: Lazy<Vec<Rule>> = Lazy::new(|| {
    let r = |id, description, pat: &str| Rule {
        id,
        description,
        re: Regex::new(pat).expect("valid secret regex"),
    };
    vec![
        r(
            "private-key",
            "Private key block",
            r"-----BEGIN (?:RSA |EC |DSA |OPENSSH |PGP |ENCRYPTED )?PRIVATE KEY(?: BLOCK)?-----",
        ),
        r(
            "github-token",
            "GitHub token",
            r"\b(?:gh[pousr]_[A-Za-z0-9]{36,255}|github_pat_[A-Za-z0-9_]{60,255})\b",
        ),
        r(
            "aws-access-key",
            "AWS access key ID",
            r"\b(?:AKIA|ASIA|ABIA|ACCA)[0-9A-Z]{16}\b",
        ),
        r(
            "aws-secret-key",
            "AWS secret access key",
            r#"(?i)aws_?secret_?access_?key\s*[:=]\s*["']?[A-Za-z0-9/+=]{40}\b"#,
        ),
        r(
            "slack-token",
            "Slack token",
            r"\bxox[baprs]-[0-9A-Za-z-]{10,}\b",
        ),
        r(
            "slack-webhook",
            "Slack webhook URL",
            r"https://hooks\.slack\.com/services/T[A-Za-z0-9_]+/B[A-Za-z0-9_]+/[A-Za-z0-9_]+",
        ),
        r(
            "discord-webhook",
            "Discord webhook URL",
            r"https://(?:ptb\.|canary\.)?discord(?:app)?\.com/api/webhooks/\d+/[A-Za-z0-9_-]+",
        ),
        r(
            "telegram-bot-token",
            "Telegram bot token",
            r"\b\d{8,10}:AA[0-9A-Za-z_-]{33}\b",
        ),
        r(
            "stripe-key",
            "Stripe secret key",
            r"\b(?:sk|rk)_live_[0-9A-Za-z]{24,}\b",
        ),
        r(
            "google-api-key",
            "Google API key",
            r"\bAIza[0-9A-Za-z_-]{35}\b",
        ),
        r("npm-token", "npm access token", r"\bnpm_[A-Za-z0-9]{36}\b"),
        r(
            "anthropic-key",
            "Anthropic API key",
            r"\bsk-ant-[A-Za-z0-9_-]{20,}\b",
        ),
        r(
            "openai-key",
            "OpenAI API key",
            r"\bsk-(?:proj-)?[A-Za-z0-9_-]{40,}\b",
        ),
        r(
            "generic-secret",
            "Hard-coded secret assignment",
            r#"(?i)\b(?:password|passwd|secret|api_?key|access_?token|auth_?token)\s*[:=]\s*["'][^"'\s]{12,}["']"#,
        ),
    ]
});

/// File names (lower-cased) that are sensitive regardless of content.
const SENSITIVE_NAMES: &[&str] = &[
    ".env",
    ".npmrc",
    ".pypirc",
    ".netrc",
    "_netrc",
    "id_rsa",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    "credentials.json",
    "service-account.json",
    ".git-credentials",
    "secrets.json",
    "secrets.yaml",
    "secrets.yml",
    ".dev.vars",
];
const SENSITIVE_EXTS: &[&str] = &["pem", "key", "pfx", "p12", "keystore", "jks", "ppk", "kdbx"];

/// Returns a reason if the file name alone marks it as sensitive.
pub fn sensitive_file_reason(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    if name == ".env.example" || name == ".env.sample" || name == ".env.template" {
        return None;
    }
    if SENSITIVE_NAMES.contains(&name.as_str()) || name.starts_with(".env.") {
        return Some("Sensitive file name");
    }
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase());
    if let Some(ext) = ext {
        if SENSITIVE_EXTS.contains(&ext.as_str()) {
            return Some("Key or certificate file");
        }
    }
    None
}

/// Scan text content; `rel` is the display path.
pub fn scan_text(rel: &str, text: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.len() > 4000 {
            continue; // minified blobs: skip to keep the scan fast
        }
        for rule in RULES.iter() {
            if rule.re.is_match(line) {
                out.push(Finding {
                    path: rel.to_string(),
                    line: i + 1,
                    rule: rule.id,
                    description: rule.description,
                    excerpt: redact(line.trim()).chars().take(160).collect(),
                });
                break;
            }
        }
    }
    out
}

/// Scan a single file on disk (name + content).
pub fn scan_file(root: &Path, path: &Path) -> Vec<Finding> {
    let rel = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");
    let mut out = Vec::new();
    if let Some(reason) = sensitive_file_reason(path) {
        out.push(Finding {
            path: rel.clone(),
            line: 0,
            rule: "sensitive-file",
            description: reason,
            excerpt: String::new(),
        });
    }
    let Ok(meta) = std::fs::metadata(path) else {
        return out;
    };
    if !meta.is_file() || meta.len() > MAX_SCAN_BYTES {
        return out;
    }
    if let Ok(bytes) = std::fs::read(path) {
        if bytes.iter().take(8000).any(|b| *b == 0) {
            return out; // binary
        }
        let text = String::from_utf8_lossy(&bytes);
        out.extend(scan_text(&rel, &text));
    }
    out
}

static REDACT: Lazy<Vec<Regex>> = Lazy::new(|| {
    let mut v: Vec<Regex> = RULES
        .iter()
        .filter(|r| r.id != "generic-secret" && r.id != "private-key")
        .map(|r| r.re.clone())
        .collect();
    v.push(Regex::new(r"https://api\.telegram\.org/bot[^/\s]+").unwrap());
    v.push(Regex::new(r"(?i)(authorization:\s*(?:bearer|token|basic)\s+)\S+").unwrap());
    v.push(Regex::new(r"(https?://)[^/\s:@]+:[^/\s@]+@").unwrap());
    v
});

/// Redact known secret formats from a string so it is safe to log or display.
pub fn redact(input: &str) -> String {
    let mut s = input.to_string();
    for re in REDACT.iter() {
        s = re
            .replace_all(&s, |caps: &regex::Captures| {
                if caps.len() > 1 {
                    format!("{}[REDACTED]", &caps[1])
                } else {
                    "[REDACTED]".to_string()
                }
            })
            .into_owned();
    }
    s
}

/// Mask a URL for display: keep scheme+host, hide path and query.
pub fn mask_url(url: &str) -> String {
    match url.find("://") {
        Some(i) => {
            let rest = &url[i + 3..];
            let host = rest.split(['/', '?']).next().unwrap_or("");
            format!("{}://{}/…", &url[..i], host)
        }
        None => "[hidden]".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_github_token() {
        let f = scan_text(
            "a.txt",
            "token = ghp_abcdefghijklmnopqrstuvwxyz0123456789AB",
        );
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].rule, "github-token");
        assert!(!f[0].excerpt.contains("ghp_abc"));
    }

    #[test]
    fn detects_private_key_and_aws() {
        let t = "-----BEGIN OPENSSH PRIVATE KEY-----\nAKIAIOSFODNN7EXAMPLE\n";
        let f = scan_text("k", t);
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].rule, "private-key");
        assert_eq!(f[1].rule, "aws-access-key");
    }

    #[test]
    fn detects_discord_webhook() {
        let f = scan_text(
            "c",
            "url: https://discord.com/api/webhooks/123456789/abcDEF-_xyz",
        );
        assert_eq!(f[0].rule, "discord-webhook");
    }

    #[test]
    fn clean_text_has_no_findings() {
        assert!(scan_text("x.rs", "fn main() { println!(\"hello\"); }").is_empty());
    }

    #[test]
    fn sensitive_names() {
        assert!(sensitive_file_reason(Path::new("proj/.env")).is_some());
        assert!(sensitive_file_reason(Path::new(".env.production")).is_some());
        assert!(sensitive_file_reason(Path::new("cert.PFX")).is_some());
        assert!(sensitive_file_reason(Path::new(".env.example")).is_none());
        assert!(sensitive_file_reason(Path::new("main.rs")).is_none());
    }

    #[test]
    fn redaction() {
        let s = redact("Authorization: Bearer abc123 and https://user:pw@github.com/x");
        assert!(!s.contains("abc123"));
        assert!(!s.contains("user:pw"));
        let s = redact("https://api.telegram.org/bot12345:secret/sendMessage");
        assert!(!s.contains("secret"));
        assert_eq!(
            mask_url("https://discord.com/api/webhooks/1/abc"),
            "https://discord.com/…"
        );
    }

    #[test]
    fn scan_file_skips_binary() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("bin.dat");
        std::fs::write(&p, b"\0\0AKIAIOSFODNN7EXAMPLE").unwrap();
        assert!(scan_file(d.path(), &p).is_empty());
    }
}
