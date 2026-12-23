// SPDX-License-Identifier: Apache-2.0
//! `gitdrop` — command-line interface sharing the GitDrop core and its safety
//! checks with the desktop app.
//!
//! Exit codes: 0 success · 1 error · 2 usage · 3 not a repository ·
//! 4 sign-in required · 5 refused for safety · 6 checks failed.

use clap::{Args, Parser, Subcommand};
use gitdrop_app::{accounts, publish};
use gitdrop_git::{health, Git, PullMode};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "gitdrop", version, about = "GitDrop by FoulFoxHacks — Explore. Develop. Automate. Publish.", long_about = None)]
struct Cli {
    /// Output machine-readable JSON.
    #[arg(long, global = true)]
    json: bool,
    /// Repository / folder to operate on (default: current directory).
    #[arg(short = 'C', long = "dir", global = true, value_name = "PATH")]
    dir: Option<PathBuf>,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Initialize a Git repository (optionally with a .gitignore for the detected project type).
    Init {
        #[arg(long, default_value = "main")]
        branch: String,
        /// Write a suggested .gitignore if none exists.
        #[arg(long)]
        gitignore: bool,
    },
    /// Show project information and register the folder in GitDrop's recent list.
    Open,
    /// Show branch, upstream and changed files.
    Status,
    /// Stage changes and create a commit.
    Commit {
        #[arg(short, long)]
        message: String,
        /// Stage all changes first (git add --all).
        #[arg(short, long)]
        all: bool,
        /// Specific paths to stage first.
        paths: Vec<String>,
    },
    /// List, create, switch or delete branches.
    Branch(BranchArgs),
    /// Fetch, pull (fast-forward by default) and push the current branch. Never force-pushes.
    Sync {
        /// Pull with rebase instead of fast-forward only.
        #[arg(long)]
        rebase: bool,
        /// Only fetch and pull; do not push.
        #[arg(long)]
        no_push: bool,
    },
    /// Clone a repository (URL or owner/name for GitHub).
    Clone {
        source: String,
        dest: Option<PathBuf>,
    },
    /// Publish the folder to a new or existing GitHub repository.
    Publish(PublishArgs),
    /// Repository health diagnostics.
    Health,
    /// Check the environment: Git, LFS, identity, GitHub sign-in, data dir.
    Doctor,
    /// Create and push a release tag; optionally create a GitHub release.
    Release(ReleaseArgs),
    /// Sign in to GitHub (device flow, or import from the GitHub CLI with --gh).
    Login {
        /// Import the token from an existing `gh auth login`.
        #[arg(long)]
        gh: bool,
        /// Request access to private repositories.
        #[arg(long)]
        private: bool,
    },
    /// Sign out and remove the token from the OS credential vault.
    Logout { login: Option<String> },
    /// Show the active GitHub account.
    Whoami,
    /// Notification webhooks.
    #[command(subcommand)]
    Webhook(WebhookCmd),
    /// Automation workflows.
    #[command(subcommand)]
    Automation(AutomationCmd),
}

#[derive(Args)]
struct BranchArgs {
    /// Create a branch with this name.
    #[arg(long, conflicts_with_all = ["switch", "delete"])]
    create: Option<String>,
    /// Switch to this branch.
    #[arg(long)]
    switch: Option<String>,
    /// Delete this (merged) local branch.
    #[arg(long)]
    delete: Option<String>,
    /// Allow deleting an unmerged branch (requires --yes).
    #[arg(long, requires = "delete")]
    force: bool,
    /// Confirm a destructive action.
    #[arg(long)]
    yes: bool,
    /// Include remote branches in the list.
    #[arg(short, long)]
    remote: bool,
}

#[derive(Args)]
struct PublishArgs {
    /// Repository name (default: folder name).
    #[arg(long)]
    name: Option<String>,
    #[arg(long)]
    description: Option<String>,
    /// Create a public repository (default: private).
    #[arg(long)]
    public: bool,
    #[arg(long, default_value = "main")]
    branch: String,
    #[arg(short, long, default_value = "Initial commit")]
    message: String,
    /// Create under an organization.
    #[arg(long)]
    org: Option<String>,
    /// Exclude detected sensitive files automatically (recommended).
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    exclude_secrets: bool,
    /// Only show the publish plan; change nothing.
    #[arg(long)]
    dry_run: bool,
}

#[derive(Args)]
struct ReleaseArgs {
    /// Tag name, e.g. v1.2.0.
    tag: String,
    #[arg(short, long)]
    message: Option<String>,
    /// Push the tag to this remote.
    #[arg(long, default_value = "origin")]
    remote: String,
    /// Also create a GitHub release (draft unless --publish).
    #[arg(long)]
    github: bool,
    /// Publish the GitHub release immediately instead of creating a draft.
    #[arg(long, requires = "github")]
    publish: bool,
    #[arg(long, requires = "github")]
    prerelease: bool,
}

#[derive(Subcommand)]
enum WebhookCmd {
    /// List notification rules.
    List,
    /// Send a test notification through a rule (by id or name).
    Test {
        rule: String,
        /// Required: confirms that a real message will be sent.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum AutomationCmd {
    /// List automation workflows.
    List,
    /// Validate a workflow JSON file.
    Validate { file: PathBuf },
    /// Run a saved workflow now against a manual event (actions limited to safe Git operations).
    Run {
        workflow: String,
        #[arg(long)]
        yes: bool,
    },
}

struct Out {
    json: bool,
}

impl Out {
    fn emit(&self, value: serde_json::Value, human: impl FnOnce()) {
        if self.json {
            println!(
                "{}",
                serde_json::to_string_pretty(&value).unwrap_or_default()
            );
        } else {
            human();
        }
    }
}

#[derive(Debug)]
struct Fail {
    code: u8,
    msg: String,
}

fn fail(code: u8, msg: impl std::fmt::Display) -> Fail {
    Fail {
        code,
        msg: gitdrop_security::redact(&msg.to_string()),
    }
}

impl From<gitdrop_git::GitError> for Fail {
    fn from(e: gitdrop_git::GitError) -> Self {
        let code = match e {
            gitdrop_git::GitError::NotARepo(_) => 3,
            gitdrop_git::GitError::Refused(_) => 5,
            _ => 1,
        };
        fail(code, e)
    }
}
impl From<gitdrop_github::GhError> for Fail {
    fn from(e: gitdrop_github::GhError) -> Self {
        let code = if matches!(
            e,
            gitdrop_github::GhError::NotSignedIn | gitdrop_github::GhError::Unauthorized
        ) {
            4
        } else {
            1
        };
        fail(code, e)
    }
}
impl From<gitdrop_core::Error> for Fail {
    fn from(e: gitdrop_core::Error) -> Self {
        fail(1, e)
    }
}

type R = Result<(), Fail>;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let out = Out { json: cli.json };
    let dir = cli
        .dir
        .clone()
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");
    match rt.block_on(run(cli.command, &dir, &out)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(f) => {
            if out.json {
                println!("{}", json!({ "error": f.msg, "code": f.code }));
            } else {
                eprintln!("error: {}", f.msg);
            }
            ExitCode::from(f.code)
        }
    }
}

fn repo_git(dir: &Path) -> Result<(Git, PathBuf), Fail> {
    let g = Git::new(dir);
    let top = g
        .toplevel()
        .ok_or_else(|| fail(3, format!("not a Git repository: {}", dir.display())))?;
    Ok((Git::new(&top), top))
}

fn store() -> Result<std::sync::Mutex<gitdrop_core::store::Store>, Fail> {
    Ok(std::sync::Mutex::new(gitdrop_app::open_store()?))
}

async fn record(kind: &str, top: &Path, branch: &str, status: &str, ref_id: &str, msg: &str) {
    if let Ok(s) = store() {
        let ev = gitdrop_app::local_event(
            kind,
            &gitdrop_app::repo_name(top),
            branch,
            status,
            ref_id,
            msg,
        );
        let engine = gitdrop_notify::Engine::new();
        let _ = gitdrop_app::emit(&s, &engine, ev).await;
    }
}

async fn run(cmd: Cmd, dir: &Path, out: &Out) -> R {
    match cmd {
        Cmd::Init { branch, gitignore } => {
            let g = Git::new(dir);
            if g.is_repo() {
                return Err(fail(
                    5,
                    format!("{} is already inside a Git repository", dir.display()),
                ));
            }
            g.init(&branch)?;
            let mut wrote = false;
            if gitignore && !dir.join(".gitignore").exists() {
                let info = gitdrop_core::project::detect(dir);
                std::fs::write(
                    dir.join(".gitignore"),
                    gitdrop_core::project::gitignore_template(&info.kinds),
                )
                .map_err(|e| fail(1, e))?;
                wrote = true;
            }
            record(
                "repo.initialized",
                dir,
                &branch,
                "success",
                "",
                "Repository initialized",
            )
            .await;
            out.emit(
                json!({"initialized": dir, "branch": branch, "gitignore": wrote}),
                || {
                    println!(
                        "Initialized Git repository in {} on branch '{branch}'",
                        dir.display()
                    );
                    if wrote {
                        println!("Wrote .gitignore");
                    }
                },
            );
        }
        Cmd::Open => {
            let info = gitdrop_core::project::detect(dir);
            let path = gitdrop_core::paths::canonical(dir)?;
            if let Ok(s) = store() {
                let _ = s.lock().unwrap().touch_workspace(
                    &path.display().to_string(),
                    &gitdrop_app::repo_name(&path),
                    gitdrop_core::now_ms(),
                );
            }
            out.emit(json!({"path": path, "project": info}), || {
                println!("{}", path.display());
                println!(
                    "Project: {}",
                    if info.labels.is_empty() {
                        "generic folder".into()
                    } else {
                        info.labels.join(", ")
                    }
                );
                println!(
                    "Tasks:   {}",
                    info.tasks
                        .iter()
                        .map(|t| t.id.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                println!("Added to GitDrop recent workspaces.");
            });
        }
        Cmd::Status => {
            let (g, _) = repo_git(dir)?;
            let st = g.status()?;
            out.emit(serde_json::to_value(&st).unwrap(), || {
                let b = if st.detached {
                    "(detached HEAD)".to_string()
                } else {
                    st.branch.clone().unwrap_or_default()
                };
                print!("On {b}");
                if let Some(u) = &st.upstream {
                    print!(" ↔ {u} (ahead {}, behind {})", st.ahead, st.behind);
                }
                println!();
                if st.merging {
                    println!("A merge is in progress.");
                }
                if st.is_clean() {
                    println!("Working tree clean.");
                }
                for e in &st.entries {
                    let tag = if e.conflicted {
                        "CONFLICT".to_string()
                    } else if e.untracked {
                        "new".into()
                    } else {
                        format!("{}{}", e.index, e.worktree)
                    };
                    println!("  {tag:>8}  {}", e.path);
                }
            });
        }
        Cmd::Commit {
            message,
            all,
            paths,
        } => {
            let (g, top) = repo_git(dir)?;
            if all {
                g.stage_all()?;
            } else if !paths.is_empty() {
                g.stage(&paths)?;
            }
            let st = g.status()?;
            if !st.entries.iter().any(|e| e.staged) {
                return Err(fail(
                    1,
                    "nothing staged to commit (use --all or pass paths)",
                ));
            }
            // Same pre-commit secret scan as the desktop app.
            let staged: Vec<String> = st
                .entries
                .iter()
                .filter(|e| e.staged && e.index != 'D')
                .map(|e| e.path.clone())
                .collect();
            let findings: Vec<_> = staged
                .iter()
                .flat_map(|p| gitdrop_security::scan_file(&top, &top.join(p)))
                .collect();
            if !findings.is_empty() {
                let mut flagged: Vec<String> = findings.iter().map(|f| f.path.clone()).collect();
                flagged.dedup();
                let _ = g.unstage(&flagged);
                let list: Vec<String> = findings
                    .iter()
                    .map(|f| format!("{}:{} {}", f.path, f.line, f.description))
                    .collect();
                return Err(fail(5, format!("possible secrets staged — commit refused and the files were unstaged:\n  {}", list.join("\n  "))));
            }
            let sha = g.commit(&message, false)?;
            let branch = g.current_branch().unwrap_or_default();
            record("commit.created", &top, &branch, "success", &sha, &message).await;
            out.emit(json!({"commit": sha, "branch": branch}), || {
                println!("[{branch} {}] {message}", &sha[..7])
            });
        }
        Cmd::Branch(a) => {
            let (g, top) = repo_git(dir)?;
            if let Some(name) = a.create {
                g.create_branch(&name, None, true)?;
                record(
                    "branch.created",
                    &top,
                    &name,
                    "success",
                    "",
                    &format!("Branch {name} created"),
                )
                .await;
                out.emit(json!({"created": name}), || {
                    println!("Created and switched to '{name}'")
                });
            } else if let Some(name) = a.switch {
                g.checkout(&name)?;
                out.emit(json!({"switched": name}), || {
                    println!("Switched to '{name}'")
                });
            } else if let Some(name) = a.delete {
                if a.force && !a.yes {
                    return Err(fail(5, "deleting an unmerged branch discards its commits; re-run with --force --yes to confirm"));
                }
                g.delete_branch(&name, a.force)?;
                record(
                    "branch.deleted",
                    &top,
                    &name,
                    "success",
                    "",
                    &format!("Branch {name} deleted"),
                )
                .await;
                out.emit(json!({"deleted": name}), || {
                    println!("Deleted branch '{name}'")
                });
            } else {
                let list: Vec<_> = g
                    .branches()?
                    .into_iter()
                    .filter(|b| a.remote || !b.remote)
                    .collect();
                out.emit(serde_json::to_value(&list).unwrap(), || {
                    for b in &list {
                        let track = b
                            .upstream
                            .as_ref()
                            .map(|u| format!(" [{u}: +{} -{}]", b.ahead, b.behind))
                            .unwrap_or_default();
                        println!("{} {}{track}", if b.current { "*" } else { " " }, b.name);
                    }
                });
            }
        }
        Cmd::Sync { rebase, no_push } => {
            let (g, top) = repo_git(dir)?;
            let s = store()?;
            let g = g.with_github_token(accounts::active_token(&s.lock().unwrap()));
            let branch = g
                .current_branch()
                .ok_or_else(|| fail(5, "HEAD is detached; check out a branch to sync"))?;
            g.fetch(None)?;
            let st = g.status()?;
            let mut pulled = false;
            if st.upstream.is_some() && st.behind > 0 {
                g.pull(if rebase { PullMode::Rebase } else { PullMode::FastForwardOnly }).map_err(|e| {
                    fail(1, format!("{e}\nhint: the branch has diverged; re-run with --rebase or merge manually. GitDrop never force-pushes."))
                })?;
                pulled = true;
            }
            let mut pushed = false;
            let st = g.status()?;
            if !no_push && (st.ahead > 0 || st.upstream.is_none()) {
                let remote = st
                    .upstream
                    .as_ref()
                    .and_then(|u| u.split('/').next().map(String::from))
                    .unwrap_or_else(|| "origin".into());
                g.push(&remote, &branch, st.upstream.is_none())?;
                pushed = true;
                record(
                    "push.completed",
                    &top,
                    &branch,
                    "success",
                    &g.head_oid().unwrap_or_default(),
                    &format!("Pushed {branch} to {remote}"),
                )
                .await;
            }
            out.emit(
                json!({"branch": branch, "pulled": pulled, "pushed": pushed}),
                || {
                    println!(
                        "Synced '{branch}': {}{}",
                        if pulled { "pulled" } else { "up to date" },
                        if pushed { ", pushed" } else { "" }
                    );
                },
            );
        }
        Cmd::Clone { source, dest } => {
            let url = if source.contains("://") || source.starts_with("git@") {
                source.clone()
            } else if source.matches('/').count() == 1 {
                format!("https://github.com/{source}.git")
            } else {
                return Err(fail(2, "source must be a URL or owner/name"));
            };
            let name = url
                .trim_end_matches('/')
                .trim_end_matches(".git")
                .rsplit('/')
                .next()
                .unwrap_or("repo")
                .to_string();
            let dest = dest.unwrap_or_else(|| dir.join(&name));
            let s = store()?;
            let token = accounts::active_token(&s.lock().unwrap());
            Git::clone_repo(&url, &dest, token)?;
            record(
                "repo.cloned",
                &dest,
                "",
                "success",
                "",
                &format!("Cloned {}", gitdrop_security::redact(&url)),
            )
            .await;
            out.emit(json!({"cloned": dest}), || {
                println!("Cloned into {}", dest.display())
            });
        }
        Cmd::Publish(a) => {
            let plan = publish::plan(dir).map_err(|e| fail(1, e))?;
            if a.dry_run {
                out.emit(serde_json::to_value(&plan).unwrap(), || {
                    println!("Publish plan for {}", plan.path);
                    println!("  Suggested name: {}", plan.suggested_name);
                    println!("  Project:        {}", plan.project.labels.join(", "));
                    println!(
                        "  Files:          {} ({} bytes)",
                        plan.file_count, plan.total_bytes
                    );
                    println!(
                        "  Git repo:       {}",
                        if plan.is_repo {
                            "yes"
                        } else {
                            "no (will initialize)"
                        }
                    );
                    if !plan.findings.is_empty() {
                        println!("  Possible secrets (will be excluded):");
                        for f in &plan.findings {
                            println!("    {}:{} {}", f.path, f.line, f.description);
                        }
                    }
                    if !plan.lfs.blocked_files.is_empty() {
                        println!(
                            "  Files over 100 MB (GitHub will reject): {}",
                            plan.lfs.blocked_files.len()
                        );
                    }
                });
                return Ok(());
            }
            let s = store()?;
            let (login, token) = {
                let st = s.lock().unwrap();
                (accounts::active_login(&st), accounts::active_token(&st))
            };
            let token = token.ok_or_else(|| fail(4, "sign in first: gitdrop login"))?;
            let client = gitdrop_github::Client::new(Some(token.clone()));
            let owner = match login {
                Some(l) => l,
                None => client.user().await?.login,
            };
            let opts = publish::PublishOptions {
                path: dir.display().to_string(),
                owner,
                name: a.name.unwrap_or(plan.suggested_name.clone()),
                description: a.description,
                private: !a.public,
                branch: a.branch,
                gitignore: plan.gitignore_suggestion.clone(),
                exclude: if a.exclude_secrets {
                    plan.suggested_exclusions.clone()
                } else {
                    vec![]
                },
                lfs_patterns: vec![],
                commit_message: a.message,
                allow_secrets: false,
                org: a.org,
            };
            let provider = publish::GitHubProvider(client, Some(token));
            let json_mode = out.json;
            let res = publish::execute(&opts, &provider, &move |step, msg| {
                if !json_mode {
                    println!("  {step:>9}  {msg}");
                }
            })
            .await
            .map_err(|e| {
                fail(
                    if matches!(e, publish::PublishError::Secrets(_)) {
                        5
                    } else {
                        1
                    },
                    e,
                )
            })?;
            record(
                "repo.published",
                dir,
                &res.branch,
                "success",
                &res.commit,
                &format!("Published to {}", res.html_url),
            )
            .await;
            out.emit(serde_json::to_value(&res).unwrap(), || {
                println!("Published: {}", res.html_url)
            });
        }
        Cmd::Health => {
            let r = health::diagnose(dir);
            let errors = r
                .diagnostics
                .iter()
                .filter(|d| d.severity == "error")
                .count();
            out.emit(serde_json::to_value(&r).unwrap(), || {
                println!("Health score: {}/100", r.score);
                for d in &r.diagnostics {
                    println!("  [{}] {} — {}", d.severity, d.title, d.fix);
                }
            });
            if errors > 0 {
                return Err(fail(6, format!("{errors} health error(s)")));
            }
        }
        Cmd::Doctor => {
            let git = gitdrop_git::git_version();
            let lfs = gitdrop_git::lfs_version();
            let id = Git::new(dir).identity();
            let s = store()?;
            let (login, has_token) = {
                let st = s.lock().unwrap();
                (
                    accounts::active_login(&st),
                    accounts::active_token(&st).is_some(),
                )
            };
            let gh_cli = gitdrop_github::auth::gh_cli_token().is_some();
            let client_id = gitdrop_github::auth::default_client_id().is_some();
            let v = json!({
                "version": env!("CARGO_PKG_VERSION"),
                "git": git, "gitLfs": lfs,
                "identity": { "name": id.global_name, "email": id.global_email },
                "github": { "account": login, "token": has_token, "ghCliAvailable": gh_cli, "deviceFlowClientId": client_id },
                "dataDir": gitdrop_app::data_dir(),
            });
            let ok = git.is_some();
            out.emit(v, || {
                let mark = |b: bool| if b { "ok " } else { "!! " };
                println!("GitDrop {}", env!("CARGO_PKG_VERSION"));
                println!(
                    "{} Git            {}",
                    mark(git.is_some()),
                    git.clone()
                        .unwrap_or("not found — install from https://git-scm.com".into())
                );
                println!(
                    "{} Git LFS        {}",
                    mark(lfs.is_some()),
                    lfs.clone().unwrap_or("not installed (optional)".into())
                );
                println!(
                    "{} Identity       {} <{}>",
                    mark(id.global_name.is_some()),
                    id.global_name.clone().unwrap_or("-".into()),
                    id.global_email.clone().unwrap_or("-".into())
                );
                println!(
                    "{} GitHub         {}",
                    mark(has_token),
                    login
                        .clone()
                        .map(|l| format!("signed in as {l}"))
                        .unwrap_or("not signed in (gitdrop login)".into())
                );
                println!(
                    "   GitHub CLI     {}",
                    if gh_cli {
                        "available for import (gitdrop login --gh)"
                    } else {
                        "not signed in"
                    }
                );
                println!(
                    "   Device flow    {}",
                    if client_id {
                        "configured"
                    } else {
                        "no OAuth client ID configured (use --gh)"
                    }
                );
                println!("   Data           {}", gitdrop_app::data_dir().display());
            });
            if !ok {
                return Err(fail(6, "Git is required"));
            }
        }
        Cmd::Release(a) => {
            let (g, top) = repo_git(dir)?;
            let s = store()?;
            let token = accounts::active_token(&s.lock().unwrap());
            let g = g.with_github_token(token.clone());
            g.create_tag(&a.tag, Some(a.message.as_deref().unwrap_or(&a.tag)), None)?;
            g.push_tag(&a.remote, &a.tag)?;
            let mut url = None;
            if a.github {
                let remote = g
                    .remotes()?
                    .into_iter()
                    .find(|r| r.name == a.remote)
                    .ok_or_else(|| fail(1, "remote not found"))?;
                let (owner, name) = remote
                    .github_slug()
                    .ok_or_else(|| fail(1, "remote is not a GitHub repository"))?;
                let client = gitdrop_github::Client::new(token);
                let rel = client
                    .create_release(
                        &owner,
                        &name,
                        &gitdrop_github::CreateRelease {
                            tag_name: a.tag.clone(),
                            target_commitish: None,
                            name: a.tag.clone(),
                            body: a.message.clone().unwrap_or_default(),
                            draft: !a.publish,
                            prerelease: a.prerelease,
                            generate_release_notes: true,
                        },
                    )
                    .await?;
                url = Some(rel.html_url);
            }
            record(
                "release.created",
                &top,
                "",
                "success",
                &a.tag,
                &format!("Release {}", a.tag),
            )
            .await;
            out.emit(json!({"tag": a.tag, "release": url}), || {
                println!("Tagged and pushed {}", a.tag);
                if let Some(u) = &url {
                    println!(
                        "GitHub release: {u}{}",
                        if a.publish { "" } else { " (draft)" }
                    );
                }
            });
        }
        Cmd::Login { gh, private } => {
            let s = store()?;
            let token = if gh {
                gitdrop_github::auth::gh_cli_token()
                    .ok_or_else(|| fail(4, "GitHub CLI is not signed in (run `gh auth login`)"))?
            } else {
                let cid = gitdrop_github::auth::default_client_id().ok_or_else(|| fail(4, "no OAuth client ID configured; set GITDROP_GITHUB_CLIENT_ID or use `gitdrop login --gh`"))?;
                let dc = gitdrop_github::auth::start_device_flow(
                    gitdrop_github::WEB,
                    &cid,
                    gitdrop_github::auth::scopes(private),
                )
                .await?;
                eprintln!(
                    "Open {} and enter the code: {}",
                    dc.verification_uri, dc.user_code
                );
                let mut interval = dc.interval.max(5);
                let deadline =
                    std::time::Instant::now() + std::time::Duration::from_secs(dc.expires_in);
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(interval)).await;
                    if std::time::Instant::now() > deadline {
                        return Err(fail(4, "the code expired; run login again"));
                    }
                    match gitdrop_github::auth::poll_device_flow(
                        gitdrop_github::WEB,
                        &cid,
                        &dc.device_code,
                    )
                    .await?
                    {
                        gitdrop_github::auth::PollResult::Token { token, .. } => break token,
                        gitdrop_github::auth::PollResult::SlowDown { interval: i } => interval = i,
                        gitdrop_github::auth::PollResult::Pending => {}
                        gitdrop_github::auth::PollResult::Denied => {
                            return Err(fail(4, "access was denied"))
                        }
                        gitdrop_github::auth::PollResult::Expired => {
                            return Err(fail(4, "the code expired; run login again"))
                        }
                    }
                }
            };
            let acct =
                accounts::add_with_token(&s, token, if gh { "gh-cli" } else { "device-flow" })
                    .await?;
            out.emit(serde_json::to_value(&acct).unwrap(), || {
                println!(
                    "Signed in as {} (token stored in the OS credential vault)",
                    acct.login
                )
            });
        }
        Cmd::Logout { login } => {
            let s = store()?;
            let st = s.lock().unwrap();
            let login = login
                .or_else(|| accounts::active_login(&st))
                .ok_or_else(|| fail(4, "not signed in"))?;
            accounts::remove(&st, &login)?;
            out.emit(json!({"signedOut": login}), || {
                println!("Signed out {login}")
            });
        }
        Cmd::Whoami => {
            let s = store()?;
            let client = accounts::client(&s.lock().unwrap());
            let u = client.user().await?;
            out.emit(serde_json::to_value(&u).unwrap(), || {
                println!("{} ({})", u.login, u.html_url)
            });
        }
        Cmd::Webhook(WebhookCmd::List) => {
            let s = store()?;
            let rules = gitdrop_app::load_rules(&s.lock().unwrap());
            out.emit(serde_json::to_value(&rules).unwrap(), || {
                if rules.is_empty() {
                    println!(
                        "No notification rules. Create them in the GitDrop app (Notifications)."
                    );
                }
                for r in &rules {
                    println!(
                        "{} {}  [{}] → {}  {}",
                        if r.enabled { "●" } else { "○" },
                        r.name,
                        r.triggers.join(","),
                        r.destination.label(),
                        r.id
                    );
                }
            });
        }
        Cmd::Webhook(WebhookCmd::Test { rule, yes }) => {
            if !yes {
                return Err(fail(5, "this sends a real message to the rule's destination; re-run with --yes to confirm"));
            }
            let s = store()?;
            let rules = gitdrop_app::load_rules(&s.lock().unwrap());
            let r = rules
                .iter()
                .find(|r| r.id == rule || r.name == rule)
                .ok_or_else(|| fail(1, format!("no rule '{rule}'")))?;
            let engine = gitdrop_notify::Engine::new();
            let ev = gitdrop_notify::sample_event("test", "gitdrop", "main");
            let d = engine.deliver(r, &ev, &gitdrop_app::KeyringSecrets).await;
            let _ = s.lock().unwrap().upsert_delivery(&d);
            let ok = d.status == "delivered";
            out.emit(serde_json::to_value(&d).unwrap(), || {
                println!(
                    "{} after {} attempt(s){}",
                    d.status,
                    d.attempts,
                    if d.error.is_empty() {
                        String::new()
                    } else {
                        format!(": {}", d.error)
                    }
                )
            });
            if !ok {
                return Err(fail(1, "delivery failed"));
            }
        }
        Cmd::Automation(AutomationCmd::List) => {
            let s = store()?;
            let wfs: Vec<gitdrop_notify::automation::Workflow> = s
                .lock()
                .unwrap()
                .list_workflows()?
                .iter()
                .filter_map(|j| serde_json::from_str(j).ok())
                .collect();
            out.emit(serde_json::to_value(&wfs).unwrap(), || {
                if wfs.is_empty() {
                    println!("No workflows. Create them in the GitDrop app (Automation).");
                }
                for w in &wfs {
                    println!(
                        "{} {}  ({} nodes, trigger: {})  {}",
                        if w.enabled { "●" } else { "○" },
                        w.name,
                        w.nodes.len(),
                        w.trigger.kinds.join(","),
                        w.id
                    );
                }
            });
        }
        Cmd::Automation(AutomationCmd::Validate { file }) => {
            let text = std::fs::read_to_string(&file).map_err(|e| fail(1, e))?;
            let w = gitdrop_notify::automation::Workflow::import(&text).map_err(|e| fail(6, e))?;
            out.emit(
                json!({"valid": true, "name": w.name, "nodes": w.nodes.len()}),
                || println!("Valid workflow '{}' with {} nodes", w.name, w.nodes.len()),
            );
        }
        Cmd::Automation(AutomationCmd::Run { workflow, yes }) => {
            if !yes {
                return Err(fail(5, "running a workflow can push, tag and send notifications; re-run with --yes to confirm"));
            }
            let (g, top) = repo_git(dir)?;
            let s = store()?;
            let w: gitdrop_notify::automation::Workflow = s
                .lock()
                .unwrap()
                .list_workflows()?
                .iter()
                .filter_map(|j| {
                    serde_json::from_str::<gitdrop_notify::automation::Workflow>(j).ok()
                })
                .find(|w| w.id == workflow || w.name == workflow)
                .ok_or_else(|| fail(1, format!("no workflow '{workflow}'")))?;
            let host = CliHost {
                git: g.clone(),
                top: top.clone(),
            };
            let ev = gitdrop_app::local_event(
                "manual",
                &gitdrop_app::repo_name(&top),
                &g.current_branch().unwrap_or_default(),
                "info",
                &g.head_oid().unwrap_or_default(),
                "Manual run from CLI",
            );
            let ex = gitdrop_notify::automation::execute(&w, &ev, &host, Default::default()).await;
            out.emit(serde_json::to_value(&ex).unwrap(), || {
                for st in &ex.steps {
                    println!(
                        "  [{}] {} — {}",
                        st.status,
                        st.label,
                        st.output.lines().next().unwrap_or("")
                    );
                }
                println!(
                    "Workflow {}{}",
                    ex.status,
                    if ex.error.is_empty() {
                        String::new()
                    } else {
                        format!(": {}", ex.error)
                    }
                );
            });
            if ex.status != "succeeded" {
                return Err(fail(1, format!("workflow {}", ex.status)));
            }
        }
    }
    Ok(())
}

/// CLI automation host: safe Git actions only. Task execution and approvals
/// are interactive desktop features and are refused here.
struct CliHost {
    git: Git,
    top: PathBuf,
}

impl gitdrop_notify::automation::ActionHost for CliHost {
    fn action<'a>(
        &'a self,
        action: &'a str,
        config: &'a serde_json::Value,
        e: &'a gitdrop_core::store::EventRecord,
        _trusted: bool,
    ) -> gitdrop_notify::automation::BoxFut<'a, Result<String, String>> {
        Box::pin(async move {
            let r = match action {
                "gitFetch" => self.git.fetch(None).map(|o| o.stderr),
                "gitPull" => self.git.pull(PullMode::FastForwardOnly).map(|o| o.stdout),
                "gitPush" => {
                    let b = self.git.current_branch().ok_or("detached HEAD")?;
                    self.git.push("origin", &b, false).map(|o| o.stdout)
                }
                "createTag" => {
                    let short: String = e.ref_id.chars().take(7).collect();
                    let name = config
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .replace("{{short_ref}}", &short);
                    self.git
                        .create_tag(&name, Some(&name), None)
                        .map(|_| format!("created tag {name}"))
                }
                "healthCheck" => {
                    let r = health::diagnose(&self.top);
                    let errs: Vec<String> = r
                        .diagnostics
                        .iter()
                        .filter(|d| d.severity == "error")
                        .map(|d| d.title.clone())
                        .collect();
                    return if errs.is_empty() {
                        Ok(format!("score {}", r.score))
                    } else {
                        Err(errs.join("; "))
                    };
                }
                "log" => {
                    return Ok(config
                        .get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string())
                }
                "runTask" => {
                    return Err(
                        "task execution requires the GitDrop desktop app (approval required)"
                            .into(),
                    )
                }
                other => return Err(format!("unknown action {other}")),
            };
            r.map_err(|e| e.to_string())
        })
    }
    fn notify<'a>(
        &'a self,
        rule_id: &'a str,
        e: &'a gitdrop_core::store::EventRecord,
    ) -> gitdrop_notify::automation::BoxFut<'a, Result<String, String>> {
        Box::pin(async move {
            let s = gitdrop_app::open_store().map_err(|e| e.to_string())?;
            let rules = gitdrop_app::load_rules(&s);
            let r = rules
                .iter()
                .find(|r| r.id == rule_id)
                .ok_or("rule not found")?;
            let d = gitdrop_notify::Engine::new()
                .deliver(r, e, &gitdrop_app::KeyringSecrets)
                .await;
            let _ = s.upsert_delivery(&d);
            if d.status == "delivered" {
                Ok("delivered".into())
            } else {
                Err(d.error)
            }
        })
    }
    fn approve<'a>(
        &'a self,
        prompt: &'a str,
    ) -> gitdrop_notify::automation::BoxFut<'a, Result<bool, String>> {
        Box::pin(async move {
            eprint!("{prompt} [y/N] ");
            let mut line = String::new();
            std::io::stdin()
                .read_line(&mut line)
                .map_err(|e| e.to_string())?;
            Ok(matches!(line.trim(), "y" | "Y" | "yes"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn parses_commands() {
        let c = Cli::try_parse_from(["gitdrop", "--json", "commit", "-m", "msg", "--all"]).unwrap();
        assert!(c.json);
        assert!(matches!(c.command, Cmd::Commit { all: true, .. }));
        let c = Cli::try_parse_from(["gitdrop", "publish", "--public", "--name", "x", "--dry-run"])
            .unwrap();
        assert!(matches!(
            c.command,
            Cmd::Publish(PublishArgs {
                public: true,
                dry_run: true,
                ..
            })
        ));
        assert!(
            Cli::try_parse_from(["gitdrop", "branch", "--force"]).is_err(),
            "--force requires --delete"
        );
        assert!(Cli::try_parse_from(["gitdrop", "webhook", "test", "r"]).is_ok());
        assert!(Cli::try_parse_from(["gitdrop", "automation", "run", "w", "--yes"]).is_ok());
        assert!(
            Cli::try_parse_from(["gitdrop", "release", "v1.0.0", "--publish"]).is_err(),
            "--publish requires --github"
        );
    }
}
