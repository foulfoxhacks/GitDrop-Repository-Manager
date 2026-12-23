// SPDX-License-Identifier: Apache-2.0
//! GitHub client tests against a local mock server. No real network calls.

use gitdrop_github::auth::{poll_device_flow, start_device_flow, PollResult};
use gitdrop_github::{Client, CreateRepo, GhError};
use serde_json::json;
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn repo_json(name: &str) -> serde_json::Value {
    json!({
        "id": 1, "name": name, "full_name": format!("me/{name}"), "owner": {"login": "me"},
        "private": true, "html_url": format!("https://github.com/me/{name}"),
        "clone_url": format!("https://github.com/me/{name}.git"), "description": null,
        "default_branch": "main", "language": null, "pushed_at": null, "updated_at": null, "license": null, "permissions": null
    })
}

#[tokio::test]
async fn user_requires_token_and_sends_bearer() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/user"))
        .and(header("authorization", "Bearer t0k"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"login":"me","name":null,"avatar_url":"a","html_url":"h"}))
                .insert_header("x-ratelimit-remaining", "4999"),
        )
        .mount(&s)
        .await;
    let anon = Client::with_base(&s.uri(), None);
    assert!(matches!(anon.user().await, Err(GhError::NotSignedIn)));
    let c = Client::with_base(&s.uri(), Some("t0k".into()));
    assert_eq!(c.user().await.unwrap().login, "me");
    assert_eq!(c.rate_limit().remaining, Some(4999));
}

#[tokio::test]
async fn error_mapping() {
    let s = MockServer::start().await;
    Mock::given(path("/unauth"))
        .respond_with(
            ResponseTemplate::new(401).set_body_json(json!({"message":"Bad credentials"})),
        )
        .mount(&s)
        .await;
    Mock::given(path("/limited"))
        .respond_with(
            ResponseTemplate::new(403)
                .set_body_json(json!({"message":"API rate limit exceeded"}))
                .insert_header("x-ratelimit-remaining", "0")
                .insert_header("x-ratelimit-reset", "1700000000"),
        )
        .mount(&s)
        .await;
    Mock::given(path("/forbidden"))
        .respond_with(
            ResponseTemplate::new(403).set_body_json(json!({"message":"Must have admin rights"})),
        )
        .mount(&s)
        .await;
    let c = Client::with_base(&s.uri(), Some("t".into()));
    assert!(matches!(
        c.get::<serde_json::Value>("/unauth").await,
        Err(GhError::Unauthorized)
    ));
    assert!(matches!(
        c.get::<serde_json::Value>("/limited").await,
        Err(GhError::RateLimited { reset: 1700000000 })
    ));
    assert!(matches!(
        c.get::<serde_json::Value>("/forbidden").await,
        Err(GhError::Forbidden(_))
    ));
    assert!(matches!(
        c.get::<serde_json::Value>("/missing").await,
        Err(GhError::NotFound(_))
    ));
}

#[tokio::test]
async fn ensure_repo_is_idempotent() {
    let s = MockServer::start().await;
    // First: repo missing -> created.
    Mock::given(method("GET"))
        .and(path("/repos/me/new-one"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({"message":"Not Found"})))
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/user/repos"))
        .respond_with(ResponseTemplate::new(201).set_body_json(repo_json("new-one")))
        .expect(1)
        .mount(&s)
        .await;
    // Existing repo -> reused, no POST.
    Mock::given(method("GET"))
        .and(path("/repos/me/existing"))
        .respond_with(ResponseTemplate::new(200).set_body_json(repo_json("existing")))
        .mount(&s)
        .await;
    let c = Client::with_base(&s.uri(), Some("t".into()));
    let req = |n: &str| CreateRepo {
        name: n.into(),
        description: None,
        private: true,
        org: None,
    };
    let (r, existed) = c.ensure_repo("me", &req("new-one")).await.unwrap();
    assert!(!existed);
    assert_eq!(r.name, "new-one");
    let (r, existed) = c.ensure_repo("me", &req("existing")).await.unwrap();
    assert!(existed);
    assert_eq!(r.full_name, "me/existing");
    assert!(c.ensure_repo("me", &req("../bad")).await.is_err());
}

#[tokio::test]
async fn pagination_follows_link_header() {
    let s = MockServer::start().await;
    let next = format!("<{}/user/repos?page=2>; rel=\"next\"", s.uri());
    Mock::given(path("/user/repos"))
        .and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([repo_json("b")])))
        .mount(&s)
        .await;
    Mock::given(path("/user/repos"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!([repo_json("a")]))
                .insert_header("link", next.as_str()),
        )
        .mount(&s)
        .await;
    let c = Client::with_base(&s.uri(), Some("t".into()));
    let repos = c.my_repos(5).await.unwrap();
    assert_eq!(
        repos.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        vec!["a", "b"]
    );
}

#[tokio::test]
async fn etag_cache_serves_304() {
    let s = MockServer::start().await;
    Mock::given(path("/thing"))
        .and(header("if-none-match", "\"v1\""))
        .respond_with(ResponseTemplate::new(304))
        .mount(&s)
        .await;
    Mock::given(path("/thing"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"n": 1}))
                .insert_header("etag", "\"v1\""),
        )
        .mount(&s)
        .await;
    let c = Client::with_base(&s.uri(), Some("t".into()));
    let a: serde_json::Value = c.get("/thing").await.unwrap();
    let b: serde_json::Value = c.get("/thing").await.unwrap();
    assert_eq!(a, b);
}

#[tokio::test]
async fn device_flow() {
    let s = MockServer::start().await;
    Mock::given(method("POST")).and(path("/login/device/code")).respond_with(ResponseTemplate::new(200).set_body_json(json!({
        "device_code":"dc","user_code":"ABCD-1234","verification_uri":"https://github.com/login/device","expires_in":900,"interval":5
    }))).mount(&s).await;
    Mock::given(method("POST"))
        .and(path("/login/oauth/access_token"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"error":"authorization_pending"})),
        )
        .up_to_n_times(1)
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/login/oauth/access_token"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"access_token":"gho_x","scope":"repo"})),
        )
        .mount(&s)
        .await;
    let dc = start_device_flow(&s.uri(), "cid", "repo").await.unwrap();
    assert_eq!(dc.user_code, "ABCD-1234");
    assert_eq!(
        poll_device_flow(&s.uri(), "cid", "dc").await.unwrap(),
        PollResult::Pending
    );
    assert_eq!(
        poll_device_flow(&s.uri(), "cid", "dc").await.unwrap(),
        PollResult::Token {
            token: "gho_x".into(),
            scope: "repo".into()
        }
    );
}

#[tokio::test]
async fn runs_and_jobs() {
    let s = MockServer::start().await;
    Mock::given(path("/repos/me/r/actions/runs")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"workflow_runs":[{
        "id": 9, "name": "CI", "display_title": "fix", "head_branch": "main", "head_sha": "abc", "event": "push",
        "status": "completed", "conclusion": "failure", "workflow_id": 1, "run_number": 3, "run_attempt": 1,
        "html_url": "h", "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z", "actor": {"login":"me"}
    }]}))).mount(&s).await;
    Mock::given(path("/repos/me/r/actions/runs/9/jobs")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"jobs":[{
        "id": 5, "name": "test", "status": "completed", "conclusion": "failure", "started_at": null, "completed_at": null, "html_url": null,
        "steps": [{"name":"Run tests","status":"completed","conclusion":"failure","number":3}]
    }]}))).mount(&s).await;
    let c = Client::with_base(&s.uri(), Some("t".into()));
    let runs = c.runs("me", "r", Some("main"), 10).await.unwrap();
    assert_eq!(runs[0].conclusion.as_deref(), Some("failure"));
    let jobs = c.jobs("me", "r", 9).await.unwrap();
    assert_eq!(jobs[0].steps[0].name, "Run tests");
}
