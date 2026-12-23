// SPDX-License-Identifier: Apache-2.0
//! Automation workflows: a versioned JSON schema, validation, condition
//! evaluation and a bounded executor (step limit, overall timeout, bounded
//! per-node retries, cancellation). Actions are executed by a host
//! ([`ActionHost`]) so the engine itself never runs anything arbitrary.

use crate::glob;
use gitdrop_core::store::EventRecord;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub const SCHEMA: &str = "gitdrop.workflow/v1";
pub const ACTIONS: &[(&str, &str)] = &[
    ("runTask", "Run a project task (requires approval)"),
    ("gitFetch", "Fetch from remotes"),
    ("gitPull", "Pull (fast-forward only)"),
    ("gitPush", "Push current branch"),
    ("createTag", "Create a tag"),
    ("healthCheck", "Fail if health check reports errors"),
    ("log", "Write a message to the execution log"),
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowTrigger {
    pub kinds: Vec<String>,
    #[serde(default)]
    pub repos: Vec<String>,
    #[serde(default)]
    pub branches: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    pub id: String,
    /// `condition`, `action`, `delay`, `notify`, `approval`.
    pub kind: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub config: serde_json::Value,
    /// Next node on success / true.
    #[serde(default)]
    pub next: Option<String>,
    /// Next node on failure / false.
    #[serde(default)]
    pub on_failure: Option<String>,
    #[serde(default)]
    pub retries: u32,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Workflow {
    pub schema: String,
    pub id: String,
    pub name: String,
    pub enabled: bool,
    /// Imported workflows start untrusted; `runTask` refuses until approved.
    #[serde(default)]
    pub trusted: bool,
    pub trigger: WorkflowTrigger,
    pub start: String,
    pub nodes: Vec<Node>,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
    #[serde(default = "default_steps")]
    pub max_steps: u32,
}

fn default_timeout() -> u64 {
    30 * 60 * 1000
}
fn default_steps() -> u32 {
    100
}

impl Workflow {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn matches(&self, e: &EventRecord) -> bool {
        self.enabled
            && self.trigger.kinds.iter().any(|k| k == "*" || k == &e.kind)
            && (self.trigger.repos.is_empty()
                || self
                    .trigger
                    .repos
                    .iter()
                    .any(|r| r.eq_ignore_ascii_case(&e.repo)))
            && (self.trigger.branches.is_empty()
                || self.trigger.branches.iter().any(|b| glob(b, &e.branch)))
    }

    /// Parse imported JSON. The result is always marked untrusted.
    pub fn import(json: &str) -> Result<Self, String> {
        let mut w: Workflow =
            serde_json::from_str(json).map_err(|e| format!("invalid workflow JSON: {e}"))?;
        w.trusted = false;
        w.enabled = false;
        validate(&w)?;
        Ok(w)
    }

    /// Export without trust flag.
    pub fn export(&self) -> String {
        let mut w = self.clone();
        w.trusted = false;
        serde_json::to_string_pretty(&w).unwrap_or_default()
    }
}

/// Validate structure: schema version, unique ids, references, no cycles,
/// known node kinds/actions and bounded limits.
pub fn validate(w: &Workflow) -> Result<(), String> {
    if w.schema != SCHEMA {
        return Err(format!(
            "unsupported schema '{}', expected '{SCHEMA}'",
            w.schema
        ));
    }
    if w.name.trim().is_empty() {
        return Err("workflow name is required".into());
    }
    if w.trigger.kinds.is_empty() {
        return Err("workflow needs at least one trigger".into());
    }
    if w.nodes.is_empty() || w.nodes.len() > 200 {
        return Err("workflow must have between 1 and 200 nodes".into());
    }
    if w.max_steps == 0 || w.max_steps > 500 || w.timeout_ms == 0 || w.timeout_ms > 6 * 3600 * 1000
    {
        return Err("limits out of range (max 500 steps, 6 h timeout)".into());
    }
    let mut ids = HashSet::new();
    for n in &w.nodes {
        if !ids.insert(n.id.as_str()) {
            return Err(format!("duplicate node id '{}'", n.id));
        }
        if n.retries > 3 {
            return Err(format!("node '{}': at most 3 retries", n.id));
        }
        match n.kind.as_str() {
            "condition" => {
                let op = n.config.get("op").and_then(|v| v.as_str()).unwrap_or("");
                if !["eq", "neq", "contains", "startsWith", "glob"].contains(&op) {
                    return Err(format!(
                        "node '{}': unknown condition operator '{op}'",
                        n.id
                    ));
                }
                let field = n.config.get("field").and_then(|v| v.as_str()).unwrap_or("");
                if ![
                    "kind", "repo", "branch", "status", "source", "message", "previous",
                ]
                .contains(&field)
                {
                    return Err(format!("node '{}': unknown field '{field}'", n.id));
                }
            }
            "action" => {
                let a = n
                    .config
                    .get("action")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if !ACTIONS.iter().any(|(k, _)| *k == a) {
                    return Err(format!("node '{}': unknown action '{a}'", n.id));
                }
            }
            "delay" => {
                let ms = n.config.get("ms").and_then(|v| v.as_u64()).unwrap_or(0);
                if ms == 0 || ms > 3_600_000 {
                    return Err(format!("node '{}': delay must be 1 ms – 1 h", n.id));
                }
            }
            "notify" => {
                if n.config
                    .get("ruleId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .is_empty()
                {
                    return Err(format!("node '{}': choose a notification rule", n.id));
                }
            }
            "approval" => {}
            other => return Err(format!("node '{}': unknown kind '{other}'", n.id)),
        }
    }
    let exists = |id: &Option<String>| {
        id.as_ref()
            .map(|i| ids.contains(i.as_str()))
            .unwrap_or(true)
    };
    if !ids.contains(w.start.as_str()) {
        return Err(format!("start node '{}' does not exist", w.start));
    }
    for n in &w.nodes {
        if !exists(&n.next) || !exists(&n.on_failure) {
            return Err(format!("node '{}' links to a missing node", n.id));
        }
    }
    // Cycle detection (DFS, colours).
    let map: HashMap<&str, &Node> = w.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    fn dfs<'a>(
        id: &'a str,
        map: &HashMap<&'a str, &'a Node>,
        state: &mut HashMap<&'a str, u8>,
    ) -> bool {
        match state.get(id) {
            Some(1) => return false,
            Some(2) => return true,
            _ => {}
        }
        state.insert(id, 1);
        if let Some(n) = map.get(id) {
            for nx in [&n.next, &n.on_failure].into_iter().flatten() {
                if !dfs(nx.as_str(), map, state) {
                    return false;
                }
            }
        }
        state.insert(id, 2);
        true
    }
    let mut state = HashMap::new();
    for n in &w.nodes {
        if !dfs(n.id.as_str(), &map, &mut state) {
            return Err("workflow contains a cycle".into());
        }
    }
    Ok(())
}

/// Evaluate a condition node against the event (and previous step output).
pub fn evaluate(config: &serde_json::Value, e: &EventRecord, previous: &str) -> bool {
    let field = config.get("field").and_then(|v| v.as_str()).unwrap_or("");
    let op = config.get("op").and_then(|v| v.as_str()).unwrap_or("");
    let value = config.get("value").and_then(|v| v.as_str()).unwrap_or("");
    let actual = match field {
        "kind" => e.kind.as_str(),
        "repo" => e.repo.as_str(),
        "branch" => e.branch.as_str(),
        "status" => e.status.as_str(),
        "source" => e.source.as_str(),
        "message" => e.message.as_str(),
        "previous" => previous,
        _ => return false,
    };
    match op {
        "eq" => actual == value,
        "neq" => actual != value,
        "contains" => actual.to_lowercase().contains(&value.to_lowercase()),
        "startsWith" => actual.starts_with(value),
        "glob" => glob(value, actual),
        _ => false,
    }
}

pub type BoxFut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Capabilities supplied by the host application.
pub trait ActionHost: Send + Sync {
    /// Execute an action node. Returns output text or an error message.
    fn action<'a>(
        &'a self,
        action: &'a str,
        config: &'a serde_json::Value,
        event: &'a EventRecord,
        trusted: bool,
    ) -> BoxFut<'a, Result<String, String>>;
    /// Send a notification through a rule.
    fn notify<'a>(
        &'a self,
        rule_id: &'a str,
        event: &'a EventRecord,
    ) -> BoxFut<'a, Result<String, String>>;
    /// Ask the user to approve. `Ok(true)` = approved.
    fn approve<'a>(&'a self, prompt: &'a str) -> BoxFut<'a, Result<bool, String>>;
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StepLog {
    pub node_id: String,
    pub label: String,
    pub kind: String,
    /// `success`, `failure`, `skipped`.
    pub status: String,
    pub output: String,
    pub attempts: u32,
    pub started: i64,
    pub ended: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Execution {
    pub id: String,
    pub workflow_id: String,
    pub workflow_name: String,
    pub event_id: String,
    /// `succeeded`, `failed`, `cancelled`, `timedOut`.
    pub status: String,
    pub started: i64,
    pub ended: i64,
    pub steps: Vec<StepLog>,
    pub error: String,
}

/// Run a workflow to completion (or until cancelled / timed out).
pub async fn execute(
    w: &Workflow,
    e: &EventRecord,
    host: &dyn ActionHost,
    cancel: Arc<AtomicBool>,
) -> Execution {
    let mut ex = Execution {
        id: uuid::Uuid::new_v4().to_string(),
        workflow_id: w.id.clone(),
        workflow_name: w.name.clone(),
        event_id: e.id.clone(),
        status: "running".into(),
        started: gitdrop_core::now_ms(),
        ended: 0,
        steps: vec![],
        error: String::new(),
    };
    if let Err(err) = validate(w) {
        ex.status = "failed".into();
        ex.error = err;
        ex.ended = gitdrop_core::now_ms();
        return ex;
    }
    let timeout = Duration::from_millis(w.timeout_ms);
    let steps = &mut ex.steps;
    let run = run_nodes(w, e, host, cancel.clone(), steps);
    let result = tokio::time::timeout(timeout, run).await;
    ex.status = match result {
        Err(_) => {
            ex.error = format!("timed out after {} ms", w.timeout_ms);
            "timedOut".into()
        }
        Ok(Err(err)) => {
            ex.error = err;
            if cancel.load(Ordering::SeqCst) {
                "cancelled"
            } else {
                "failed"
            }
            .into()
        }
        Ok(Ok(ok)) => if ok { "succeeded" } else { "failed" }.into(),
    };
    ex.ended = gitdrop_core::now_ms();
    ex
}

async fn run_nodes(
    w: &Workflow,
    e: &EventRecord,
    host: &dyn ActionHost,
    cancel: Arc<AtomicBool>,
    steps: &mut Vec<StepLog>,
) -> Result<bool, String> {
    let mut current = Some(w.start.clone());
    let mut previous = String::new();
    let mut last_ok = true;
    let mut count = 0;
    while let Some(id) = current.take() {
        if cancel.load(Ordering::SeqCst) {
            return Err("cancelled by user".into());
        }
        count += 1;
        if count > w.max_steps {
            return Err(format!("step limit of {} reached", w.max_steps));
        }
        let node = w.node(&id).ok_or_else(|| format!("missing node {id}"))?;
        let started = gitdrop_core::now_ms();
        let mut attempts = 0;
        let (ok, output) = loop {
            attempts += 1;
            let r: Result<String, String> = match node.kind.as_str() {
                "condition" => {
                    let v = evaluate(&node.config, e, &previous);
                    if v {
                        Ok("true".into())
                    } else {
                        Err("false".into())
                    }
                }
                "delay" => {
                    let ms = node.config.get("ms").and_then(|v| v.as_u64()).unwrap_or(0);
                    let mut left = ms;
                    while left > 0 {
                        if cancel.load(Ordering::SeqCst) {
                            return Err("cancelled by user".into());
                        }
                        let chunk = left.min(250);
                        tokio::time::sleep(Duration::from_millis(chunk)).await;
                        left -= chunk;
                    }
                    Ok(format!("waited {ms} ms"))
                }
                "action" => {
                    let a = node
                        .config
                        .get("action")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    host.action(a, &node.config, e, w.trusted).await
                }
                "notify" => {
                    host.notify(
                        node.config
                            .get("ruleId")
                            .and_then(|v| v.as_str())
                            .unwrap_or(""),
                        e,
                    )
                    .await
                }
                "approval" => {
                    let prompt = node
                        .config
                        .get("prompt")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Continue the workflow?");
                    match host.approve(prompt).await {
                        Ok(true) => Ok("approved".into()),
                        Ok(false) => Err("rejected".into()),
                        Err(err) => Err(err),
                    }
                }
                other => Err(format!("unknown node kind {other}")),
            };
            let retryable = matches!(node.kind.as_str(), "action" | "notify");
            match r {
                Ok(o) => break (true, o),
                Err(o) if retryable && attempts <= node.retries => {
                    tokio::time::sleep(Duration::from_millis(500 * attempts as u64)).await;
                    let _ = o;
                }
                Err(o) => break (false, o),
            }
        };
        steps.push(StepLog {
            node_id: node.id.clone(),
            label: if node.label.is_empty() {
                node.kind.clone()
            } else {
                node.label.clone()
            },
            kind: node.kind.clone(),
            status: if ok { "success" } else { "failure" }.into(),
            output: gitdrop_security::redact(&output)
                .chars()
                .take(8000)
                .collect(),
            attempts,
            started,
            ended: gitdrop_core::now_ms(),
        });
        previous = output;
        last_ok = ok || node.kind == "condition";
        current = if ok {
            node.next.clone()
        } else {
            node.on_failure.clone()
        };
        // An unhandled failure (no failure branch) fails the run.
        if !ok && current.is_none() && node.kind != "condition" {
            return Ok(false);
        }
    }
    Ok(last_ok)
}

/// The example from the product spec: test → build → release/notify.
pub fn example_workflow() -> Workflow {
    let n = |id: &str,
             kind: &str,
             label: &str,
             config: serde_json::Value,
             next: Option<&str>,
             fail: Option<&str>,
             y: f64| Node {
        id: id.into(),
        kind: kind.into(),
        label: label.into(),
        config,
        next: next.map(String::from),
        on_failure: fail.map(String::from),
        retries: 0,
        x: 0.0,
        y,
    };
    use serde_json::json;
    Workflow {
        schema: SCHEMA.into(),
        id: uuid::Uuid::new_v4().to_string(),
        name: "Test and build on push to main".into(),
        enabled: false,
        trusted: false,
        trigger: WorkflowTrigger {
            kinds: vec!["push.completed".into()],
            repos: vec![],
            branches: vec!["main".into()],
        },
        start: "validate".into(),
        nodes: vec![
            n(
                "validate",
                "action",
                "Validate repository",
                json!({"action": "healthCheck"}),
                Some("test"),
                Some("diag"),
                0.0,
            ),
            n(
                "test",
                "action",
                "Run project tests",
                json!({"action": "runTask", "taskId": "npm:test"}),
                Some("build"),
                Some("diag"),
                1.0,
            ),
            n(
                "build",
                "action",
                "Build application",
                json!({"action": "runTask", "taskId": "npm:build"}),
                Some("approve"),
                Some("diag"),
                2.0,
            ),
            n(
                "approve",
                "approval",
                "Approve release",
                json!({"prompt": "Build succeeded. Create a release tag?"}),
                Some("tag"),
                None,
                3.0,
            ),
            n(
                "tag",
                "action",
                "Create release tag",
                json!({"action": "createTag", "name": "auto-{{short_ref}}"}),
                None,
                None,
                4.0,
            ),
            n(
                "diag",
                "action",
                "Capture diagnostics",
                json!({"action": "log", "message": "Workflow failed at a previous step"}),
                None,
                None,
                3.0,
            ),
        ],
        timeout_ms: default_timeout(),
        max_steps: default_steps(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample_event;
    use std::sync::Mutex;

    struct Host {
        fail: Vec<&'static str>,
        calls: Mutex<Vec<String>>,
        approve: bool,
    }
    impl ActionHost for Host {
        fn action<'a>(
            &'a self,
            action: &'a str,
            _c: &'a serde_json::Value,
            _e: &'a EventRecord,
            trusted: bool,
        ) -> BoxFut<'a, Result<String, String>> {
            Box::pin(async move {
                self.calls.lock().unwrap().push(action.to_string());
                if action == "runTask" && !trusted {
                    return Err("untrusted".into());
                }
                if self.fail.contains(&action) {
                    Err(format!("{action} failed"))
                } else {
                    Ok(format!("{action} ok"))
                }
            })
        }
        fn notify<'a>(
            &'a self,
            rule: &'a str,
            _e: &'a EventRecord,
        ) -> BoxFut<'a, Result<String, String>> {
            Box::pin(async move {
                self.calls.lock().unwrap().push(format!("notify:{rule}"));
                Ok("sent".into())
            })
        }
        fn approve<'a>(&'a self, _p: &'a str) -> BoxFut<'a, Result<bool, String>> {
            Box::pin(async move { Ok(self.approve) })
        }
    }

    fn trusted() -> Workflow {
        let mut w = example_workflow();
        w.trusted = true;
        w.enabled = true;
        w
    }

    #[test]
    fn example_is_valid_and_roundtrips() {
        let w = example_workflow();
        validate(&w).unwrap();
        let back = Workflow::import(&w.export()).unwrap();
        assert!(!back.trusted && !back.enabled);
        assert_eq!(back.nodes.len(), w.nodes.len());
    }

    #[test]
    fn validation_catches_errors() {
        let mut w = example_workflow();
        w.nodes[5].next = Some("validate".into());
        assert!(validate(&w).unwrap_err().contains("cycle"));
        let mut w = example_workflow();
        w.nodes[0].next = Some("ghost".into());
        assert!(validate(&w).is_err());
        let mut w = example_workflow();
        w.schema = "v0".into();
        assert!(validate(&w).is_err());
        let mut w = example_workflow();
        w.nodes[1].config = serde_json::json!({"action": "rm -rf"});
        assert!(validate(&w).is_err());
    }

    #[test]
    fn conditions() {
        let e = sample_event("push.completed", "gitdrop", "release/1.2");
        let c = |f: &str, op: &str, v: &str| serde_json::json!({"field": f, "op": op, "value": v});
        assert!(evaluate(&c("branch", "glob", "release/*"), &e, ""));
        assert!(evaluate(&c("repo", "eq", "gitdrop"), &e, ""));
        assert!(!evaluate(&c("repo", "neq", "gitdrop"), &e, ""));
        assert!(evaluate(&c("message", "contains", "TEST"), &e, ""));
        assert!(evaluate(&c("previous", "startsWith", "ok"), &e, "ok done"));
    }

    #[tokio::test]
    async fn happy_path() {
        let h = Host {
            fail: vec![],
            calls: Mutex::new(vec![]),
            approve: true,
        };
        let e = sample_event("push.completed", "r", "main");
        let ex = execute(&trusted(), &e, &h, Arc::new(AtomicBool::new(false))).await;
        assert_eq!(ex.status, "succeeded", "{ex:?}");
        assert_eq!(
            *h.calls.lock().unwrap(),
            vec!["healthCheck", "runTask", "runTask", "createTag"]
        );
    }

    #[tokio::test]
    async fn failure_branch_and_untrusted() {
        let h = Host {
            fail: vec![],
            calls: Mutex::new(vec![]),
            approve: true,
        };
        let e = sample_event("push.completed", "r", "main");
        let ex = execute(
            &example_workflow(),
            &e,
            &h,
            Arc::new(AtomicBool::new(false)),
        )
        .await;
        // untrusted -> runTask fails -> diagnostics branch -> ends successfully on log
        assert_eq!(
            *h.calls.lock().unwrap(),
            vec!["healthCheck", "runTask", "log"]
        );
        assert_eq!(ex.steps[1].status, "failure");
        assert_eq!(ex.status, "succeeded");
    }

    #[tokio::test]
    async fn rejection_and_cancel() {
        let h = Host {
            fail: vec![],
            calls: Mutex::new(vec![]),
            approve: false,
        };
        let e = sample_event("push.completed", "r", "main");
        let ex = execute(&trusted(), &e, &h, Arc::new(AtomicBool::new(false))).await;
        assert_eq!(ex.status, "failed");
        assert!(!h.calls.lock().unwrap().contains(&"createTag".to_string()));
        let cancel = Arc::new(AtomicBool::new(true));
        let ex = execute(&trusted(), &e, &h, cancel).await;
        assert_eq!(ex.status, "cancelled");
    }

    #[tokio::test]
    async fn retries_are_bounded_and_timeout() {
        let h = Host {
            fail: vec!["healthCheck"],
            calls: Mutex::new(vec![]),
            approve: true,
        };
        let mut w = trusted();
        w.nodes[0].retries = 2;
        w.nodes[0].on_failure = None;
        let e = sample_event("push.completed", "r", "main");
        let ex = execute(&w, &e, &h, Arc::new(AtomicBool::new(false))).await;
        assert_eq!(ex.steps[0].attempts, 3);
        assert_eq!(ex.status, "failed");

        let mut w = trusted();
        w.start = "wait".into();
        w.nodes.push(Node {
            id: "wait".into(),
            kind: "delay".into(),
            label: String::new(),
            config: serde_json::json!({"ms": 5000}),
            next: None,
            on_failure: None,
            retries: 0,
            x: 0.0,
            y: 0.0,
        });
        w.timeout_ms = 100;
        let ex = execute(&w, &e, &h, Arc::new(AtomicBool::new(false))).await;
        assert_eq!(ex.status, "timedOut");
    }
}
