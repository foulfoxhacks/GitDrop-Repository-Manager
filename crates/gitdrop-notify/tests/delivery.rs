// SPDX-License-Identifier: Apache-2.0
//! Delivery tests against a local mock server (never a live webhook).

use gitdrop_notify::{sample_event, Destination, Engine, RetryPolicy, Rule};
use std::collections::HashMap;
use wiremock::matchers::{header_exists, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn rule(dest: Destination, attempts: u32) -> Rule {
    Rule {
        id: "r".into(),
        name: "test".into(),
        enabled: true,
        triggers: vec!["*".into()],
        repos: vec![],
        branches: vec![],
        sources: vec![],
        destination: dest,
        template: None,
        retry: RetryPolicy {
            max_attempts: attempts,
            base_delay_ms: 10,
            max_delay_ms: 20,
            timeout_ms: 2000,
        },
    }
}

#[tokio::test]
async fn webhook_retries_then_succeeds() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/hook"))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(2)
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/hook"))
        .and(header_exists("x-gitdrop-signature-256"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&s)
        .await;
    let mut secrets = HashMap::new();
    secrets.insert("u".to_string(), format!("{}/hook", s.uri()));
    secrets.insert("k".to_string(), "signing".to_string());
    let eng = Engine::new();
    let r = rule(
        Destination::Webhook {
            url_secret: "u".into(),
            signing_secret: Some("k".into()),
        },
        4,
    );
    let d = eng
        .deliver(
            &r,
            &sample_event("push.completed", "repo", "main"),
            &secrets,
        )
        .await;
    assert_eq!(d.status, "delivered", "{d:?}");
    assert_eq!(d.attempts, 3);
    assert_eq!(d.response_code, Some(204));
}

#[tokio::test]
async fn client_errors_are_not_retried() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(400).set_body_string("bad"))
        .expect(1)
        .mount(&s)
        .await;
    let mut secrets = HashMap::new();
    secrets.insert("u".to_string(), format!("{}/x", s.uri()));
    let eng = Engine::new();
    let d = eng
        .deliver(
            &rule(
                Destination::Webhook {
                    url_secret: "u".into(),
                    signing_secret: None,
                },
                5,
            ),
            &sample_event("push.completed", "r", "main"),
            &secrets,
        )
        .await;
    assert_eq!(d.status, "failed");
    assert_eq!(d.attempts, 1);
    assert!(d.error.contains("400"));
}

#[tokio::test]
async fn duplicate_events_are_suppressed() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&s)
        .await;
    let mut secrets = HashMap::new();
    secrets.insert("u".to_string(), format!("{}/x", s.uri()));
    let eng = Engine::new();
    let r = rule(
        Destination::Webhook {
            url_secret: "u".into(),
            signing_secret: None,
        },
        1,
    );
    let e = sample_event("push.completed", "r", "main");
    let mut e2 = e.clone();
    e2.kind = "commit.created".into();
    e2.id = "same-id".into();
    let mut e3 = e2.clone();
    e3.ts += 1;
    assert_eq!(eng.deliver(&r, &e2, &secrets).await.status, "delivered");
    assert_eq!(eng.deliver(&r, &e3, &secrets).await.status, "duplicate");
}

#[tokio::test]
async fn telegram_and_discord_via_mock() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/botTOKEN123/sendMessage"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/webhooks/1/abc"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&s)
        .await;
    let mut secrets = HashMap::new();
    secrets.insert("tg".to_string(), "TOKEN123".to_string());
    secrets.insert("dc".to_string(), format!("{}/api/webhooks/1/abc", s.uri()));
    let eng = Engine::for_testing(&s.uri());
    let d = eng
        .deliver(
            &rule(
                Destination::Telegram {
                    token_secret: "tg".into(),
                    chat_id: "42".into(),
                },
                1,
            ),
            &sample_event("build.failed", "r", "main"),
            &secrets,
        )
        .await;
    assert_eq!(d.status, "delivered", "{d:?}");
    assert!(!d.payload.contains("TOKEN123"));
    let d = eng
        .deliver(
            &rule(
                Destination::Discord {
                    url_secret: "dc".into(),
                },
                1,
            ),
            &sample_event("build.failed", "r", "main"),
            &secrets,
        )
        .await;
    assert_eq!(d.status, "delivered", "{d:?}");
}

#[tokio::test]
async fn network_failure_reports_error() {
    let mut secrets = HashMap::new();
    secrets.insert(
        "u".to_string(),
        "http://127.0.0.1:9/unreachable".to_string(),
    );
    let eng = Engine::new();
    let d = eng
        .deliver(
            &rule(
                Destination::Webhook {
                    url_secret: "u".into(),
                    signing_secret: None,
                },
                2,
            ),
            &sample_event("push.completed", "r", "main"),
            &secrets,
        )
        .await;
    assert_eq!(d.status, "failed");
    assert_eq!(d.attempts, 2);
    assert!(d.error.contains("network error"));
}
