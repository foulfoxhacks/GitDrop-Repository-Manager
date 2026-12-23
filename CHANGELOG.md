# Changelog

All notable changes to GitDrop are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses [Semantic Versioning](https://semver.org/).

## [0.1.0] - 2026-12-22

### Added
- Tauri desktop app with a custom title bar, workspace tabs, a command palette (Ctrl+K), toasts, a notification center and a background-operations center.
- Themes: dark, light, high-contrast and system. Guided and Developer modes.
- Repository-aware explorer with previews, a CodeMirror editor, atomic saves, conflict detection and Recycle Bin deletes.
- Changes view: staging, diffs, commits with secret blocking, conflict resolution and stashes.
- History graph, branches, remotes and tags.
- One-click GitHub publish wizard: project detection, `.gitignore` suggestions, exclusions, Git LFS, secret scan, idempotent create-or-reuse, and verified push.
- GitHub dashboard: repositories, pull requests, issues, code browser and branch protection.
- CI/CD view: runs, jobs, logs, re-run, cancel, dispatch and artifacts. Release wizard with a changelog draft.
- Activity timeline with filters, GitHub sync and export.
- Notification rules for Discord, Telegram, signed webhooks and desktop, with retries, de-duplication and delivery history.
- Automation workflows (`gitdrop.workflow/v1`) with trust, approvals, limits and cancellation.
- Project tasks, gated by workspace trust, with live output.
- Repository health report with fixes.
- `gitdrop` CLI.
- Cloudflare webhook relay Worker and project website.
- Apache-2.0 license, NOTICE, trademark policy, security and privacy policies, DCO, CodeQL, cargo-deny, gitleaks, Dependabot, SHA-pinned actions, and releases with checksums, SBOM and build provenance.

[0.1.0]: https://github.com/foulfoxhacks/GitDrop-Repository-Manager/releases/tag/v0.1.0
