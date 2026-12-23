# GitDrop v0.1.0 — Build Report

Date: 2026-12-22 · Repository: https://github.com/foulfoxhacks/GitDrop-Repository-Manager

Everything listed below was actually run. Where something was not done or not verified, this report says so.

## What was built

| Component | Location | State |
|---|---|---|
| Core crates (core, security, git, github, notify, app) | `crates/` | Implemented and tested |
| `gitdrop` CLI | `crates/gitdrop-cli` | Implemented; smoke-tested on a temp repository |
| Desktop app (Tauri v2 + React 19) | `apps/desktop` | 13 views implemented; release build launches |
| Website | `apps/web` | Deployed |
| Webhook relay Worker | `workers/webhook-relay` | Deployed (no routes configured) |
| CI / CodeQL / Release workflows | `.github/workflows` | CI green on `main` |

## Verification results (local, Windows 11)

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | pass. Unit tests: security 7, core 14, git 7, github 3, notify 15, app 2, cli 2. Integration tests: git 8, github API (wiremock) 7, notify delivery 5. |
| `npm run lint` (ESLint, zero warnings) | pass |
| `npm run typecheck` | pass |
| `npm test` (Vitest) | pass, 5 tests |
| `npm run build` (desktop and web) | pass |
| Relay tests (`node --test`) | pass, 8 tests |
| `cargo audit` | No vulnerabilities in 548 crates. 3 *unmaintained* warnings (zbus/zvariant, from Tauri's Linux stack). |
| `npm run tauri build` | pass. NSIS and MSI installers produced. |
| Release app smoke test | `gitdrop-desktop.exe` started, opened the "GitDrop" window, and was still running after 10 s |
| CLI smoke test | doctor, init, status, commit, branch, health and `publish --dry-run` work. An AWS-key commit is refused (exit 5). `webhook test` without `--yes` is refused. |

Local installer checksums (SHA-256). These are unsigned local builds; the CI release builds its own:

```
e3f518b4bfa25deca8c185d3a384315cde977dd8568a3ec04b3b850236ed29af  GitDrop_0.1.0_x64-setup.exe
e672115c00d9f2cb7471ff8084620b8ce1bbf36e273179ac600fbd68e16b5ea7  GitDrop_0.1.0_x64_en-US.msi
```

## GitHub CI (first push to `main`)

All jobs passed: Rust (ubuntu-latest), Rust (windows-latest), Frontend, Webhook relay, Dependency policy (cargo-deny), and Secret scan (gitleaks). The DCO and dependency-review jobs only run on pull requests.

## Release v0.1.0

- Tag `v0.1.0` pushed. The Release workflow passed: Windows installer, Linux x64 CLI, macOS arm64 CLI, and publish.
- Published at https://github.com/foulfoxhacks/GitDrop-Repository-Manager/releases/tag/v0.1.0 with these assets:
  - `GitDrop_0.1.0_x64-setup.exe`
  - `GitDrop_0.1.0_x64_en-US.msi`
  - `gitdrop-cli-windows-x64.exe`
  - `gitdrop-cli-linux-x64`
  - `gitdrop-cli-macos-arm64`
  - `gitdrop-sbom.spdx.json`
  - `SHA256SUMS.txt`
- Checked after download: the installer matches `SHA256SUMS.txt`, and `gh attestation verify` exits 0.

## Repository protections applied

- Secret scanning and push protection: enabled
- Dependabot alerts and security updates: enabled, plus a weekly version-update config for cargo, npm and actions
- Private vulnerability reporting: enabled
- Default `GITHUB_TOKEN` workflow permissions: read-only. Workflows grant themselves extra scopes per job.
- Ruleset **Protect main**:
  - Blocks deletion and force-push.
  - Requires pull requests with resolved threads.
  - Requires these status checks: Rust (ubuntu-latest), Rust (windows-latest), Frontend, Webhook relay, Dependency policy (cargo-deny), Secret scan (gitleaks).
  - Repository admins can bypass, so the owner can still push directly.
- Ruleset **Protect release tags** (`v*`): no deletion, no moving or updating. Admins can bypass.
- All third-party actions are pinned to commit SHAs.
- Homepage, topics and settings: wiki disabled, merged branches auto-deleted. The original description was kept.

## Cloudflare deployments (via the `cf` CLI)

- **Website:** https://gitdrop.foulfoxhacks.dev (Worker `gitdrop-web`, static assets only). Serves CSP, HSTS, nosniff and related headers.
- **Webhook relay:** https://gitdrop-relay.foulfoxhacks.dev (Worker `gitdrop-webhook-relay`, with an auto-provisioned KV namespace).
  - Deployed with an **empty** `RELAY_ROUTES` secret, so every hook request is rejected with 401 until you configure routes.
  - Verified live: `/health` returns 200, and an unsigned POST returns 401.
  - To add a route: `cf workers secrets update` with `RELAY_ROUTES='{"<id>":{"secret":"<32+ chars>","url":"https://..."}}'`.
- Both are on new subdomains. No existing DNS records were changed.

## Licensing and policy files

`LICENSE` (Apache-2.0, unmodified), `NOTICE`, `TRADEMARKS.md`, `SECURITY.md`, `PRIVACY.md`, `CONTRIBUTING.md` (DCO), `CODE_OF_CONDUCT.md`, issue and PR templates, `CODEOWNERS`, `deny.toml`, `.gitleaks.toml`.

## Known limitations and follow-ups

1. **Binaries are not code-signed.** No certificate is configured, so SmartScreen will warn on first run. Releases ship SHA-256 checksums, an SPDX SBOM and GitHub build provenance instead.
2. **Browser sign-in needs an OAuth App client ID.** Register an OAuth App with Device Flow enabled. Then either set the repository variable `GITDROP_GITHUB_CLIENT_ID`, which release builds embed, or enter the ID in Settings → Advanced. Until then, "Use GitHub CLI login" works.
3. **Desktop installers are Windows-only for now.** The CLI is also built for Linux x64 and macOS arm64.
4. **The UI has no automated end-to-end tests yet.** Only unit tests and the manual launch smoke test above exist.
5. **gitleaks allowlist.** It ignores the files that contain intentional fake secrets used as test fixtures.
