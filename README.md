<p align="center"><img src="assets/gitdrop-logo.svg" width="96" alt="GitDrop logo"></p>
<h1 align="center">GitDrop</h1>
<p align="center"><b>Explore. Develop. Automate. Publish.</b><br>by FoulFoxHacks</p>
<p align="center">
  <a href="https://github.com/foulfoxhacks/GitDrop-Repository-Manager/actions/workflows/ci.yml"><img src="https://github.com/foulfoxhacks/GitDrop-Repository-Manager/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="License: Apache-2.0"></a>
  <a href="https://gitdrop.foulfoxhacks.dev">Website</a>
</p>

GitDrop is a desktop app for Windows (built with Tauri, Rust and React). It turns any project folder into a GitHub repository in one step. After that, it is one place for daily work: a repository-aware file explorer, changes and history, branches, pull requests, CI/CD runs, releases, notifications and automation.

## Features

- **One-click publish.** Detects the project type: Rust, Node, pnpm/Yarn, Python, Tauri, React, Unity, VRChat (VCC) or Resonite. It proposes a `.gitignore` and exclusions, scans for secrets, and sets up Git LFS for large files. It then creates or reuses the GitHub repository and pushes and verifies. Publishing again is safe, and GitDrop never force-pushes.
- **Explorer.** Breadcrumbs, list and grid views, multi-select, drag and drop, and search by name or contents. Git status shows on every file, along with image, Markdown and JSON previews and a CodeMirror editor that saves atomically and detects conflicts. Deletes go to the Recycle Bin, and Unity `.meta` sidecars follow their assets.
- **Changes and history.** Stage, unstage and discard, with a preview before discarding. Commits are scanned for secrets. Also covers conflict resolution, stashes, a commit graph, branches, remotes and tags.
- **GitHub.** Repositories, pull requests and reviews, issues, a remote code browser, branch protection and rate-limit awareness.
- **CI/CD and releases.** Actions runs, jobs and steps, logs with the failing lines highlighted, re-run and cancel, `workflow_dispatch`, artifacts, and a release wizard that drafts notes from your commits.
- **Notifications.** Discord, Telegram, HMAC-signed HTTPS webhooks and desktop notifications, with templates, previews, retries, de-duplication and a delivery history.
- **Automation.** Workflows made of conditions, actions, delays, approvals and notifications (`gitdrop.workflow/v1`). Each run has a step limit, a timeout and cancellation. Imported workflows start disabled and untrusted.
- **Tasks.** npm and cargo scripts plus custom tasks, with live output. They run only after you trust the workspace.
- **Health.** A repository score with one-click fixes.
- **CLI.** `gitdrop init | status | commit | branch | sync | clone | publish | health | doctor | release | login | webhook | automation`, with `--json` output.

## Install

Download the installer (`.exe` or `.msi`) and the CLI from [Releases](https://github.com/foulfoxhacks/GitDrop-Repository-Manager/releases/latest). GitDrop needs [Git](https://git-scm.com). [Git LFS](https://git-lfs.com) is optional.

> The binaries are **not code-signed yet**, so Windows SmartScreen may warn you. Check your download against `SHA256SUMS.txt`, or verify its provenance:
> `gh attestation verify GitDrop_0.1.0_x64-setup.exe --repo foulfoxhacks/GitDrop-Repository-Manager`

## Sign in to GitHub

You can sign in two ways:

- **Settings → Sign in with browser.** Uses the OAuth device flow and needs a public OAuth App client ID. Release builds include one if the maintainer has configured it. You can also enter your own client ID under *Advanced*.
- **Settings → Use GitHub CLI login.** Imports the token from an existing `gh auth login`.

Either way, the token is stored in the OS credential vault (Windows Credential Manager), never in a file.

## Build from source

```
npm install
npm run tauri dev            # run the app
npm run tauri build          # build installers into target/release/bundle
cargo run -p gitdrop-cli -- --help
```

Checks: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `npm run lint`, `npm run typecheck`, `npm test`.

## Repository layout

| Path | Contents |
|---|---|
| `crates/gitdrop-core` | Workspace confinement, file operations, project detection, SQLite store |
| `crates/gitdrop-security` | Secret detection and redaction |
| `crates/gitdrop-git` | Safe Git CLI wrapper, porcelain parsing, health checks |
| `crates/gitdrop-github` | GitHub REST client, device flow, OS-vault credentials |
| `crates/gitdrop-notify` | Notification engine and automation runner |
| `crates/gitdrop-app` | Shared app logic (accounts, publish pipeline) |
| `crates/gitdrop-cli` | `gitdrop` command-line tool |
| `apps/desktop` | Tauri desktop app (Rust commands + React UI) |
| `apps/web` | Project website |
| `workers/webhook-relay` | Optional Cloudflare Worker that relays signed notifications |

## Security and privacy

GitDrop has no telemetry. To report a vulnerability, see [SECURITY.md](SECURITY.md). For what data GitDrop stores and where, see [PRIVACY.md](PRIVACY.md).

## License

Copyright 2026 FoulFoxHacks. Licensed under the [Apache License 2.0](LICENSE); see [NOTICE](NOTICE). The GitDrop name and logo are trademarks of FoulFoxHacks; see [TRADEMARKS.md](TRADEMARKS.md). Contributions require a [DCO sign-off](CONTRIBUTING.md).
