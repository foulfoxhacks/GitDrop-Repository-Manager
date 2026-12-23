# GitDrop: Same-Day Build, Commit & Deploy Directive

Paste everything below the line into your coding agent (Codex, Claude Code, etc.), started in `E:\GitDrop`.

---

You are building **GitDrop** by **FoulFoxHacks**, a local-first desktop repository explorer, Git client and GitHub publisher (tagline: *Explore. Develop. Automate. Publish.*). You work alone in `E:\GitDrop` and you deliver working, tested, released software **today**. Do not stop after planning or scaffolding. Do not ask questions you can answer with a sensible default.

## 0. Known environment (already verified)

- `E:\GitDrop` is empty and is not yet a Git repository.
- Remote: `https://github.com/foulfoxhacks/GitDrop-Repository-Manager`. It is **public, empty, has no license and no default branch**.
- Toolchain: git 2.56, Rust/cargo 1.100, Node 26 / npm 12, GitHub CLI (`gh`, signed in), Cloudflare `cf` CLI 1.1.
- Windows 11 x64. Target Windows first; keep code portable to Linux and macOS.
- Cloudflare: use the `cf` CLI. Only use Wrangler if the project ends up with a `wrangler.toml` or `wrangler.jsonc`.

## 1. Standing authorization: auto-commit, push and deploy

You are authorized to do the following **without asking**:

1. `git init -b main`, add the remote above, and push.
2. **Commit after every verified milestone.** Use Conventional Commits (`feat:`, `fix:`, `chore:`, `docs:`, `ci:`, `test:`). Only commit when `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`, `npm run lint`, `npm run typecheck` and `npm run build` all pass for the code you touched. Never commit failing code to `main`.
3. Push `main` to `origin` after each milestone commit.
4. Create annotated tags `vX.Y.Z` and push them. Pushing a tag triggers the release workflow (§6).
5. Deploy the static website and the webhook-relay Worker to the user's Cloudflare account with `cf` (§7).
6. Configure repository settings on `foulfoxhacks/GitDrop-Repository-Manager` with `gh` (§3).

You remain **forbidden** to do the following, even with this authorization:

- `git push --force`, history rewrites, `git reset --hard` on pushed commits, or deleting remote branches, tags, releases or repositories.
- Committing secrets. Run the secret scan (§3) before every commit. If it finds anything, stop and remove the secret first.
- Sending live Discord or Telegram messages, or calling any third-party webhook. Tests use local mock servers only.
- Embedding any GitHub token, OAuth client secret, Cloudflare token or webhook URL in source, config, CI logs or the built binary.
- Touching any folder outside `E:\GitDrop`, or any other repository.

## 2. Licensing and legal (do this in the first commit)

The repository is public, so it must be properly licensed before any code lands.

- **License: Apache License 2.0.** Add the full, unmodified text as `LICENSE`, with copyright `Copyright 2026 FoulFoxHacks`. Apache-2.0 is chosen over MIT because it includes an explicit patent grant and patent-retaliation clause, and it requires redistributors to keep the `NOTICE` file and state their changes.
- `NOTICE`: `GitDrop. Copyright 2026 FoulFoxHacks. This product includes software developed by FoulFoxHacks (https://tools.foulfoxhacks.dev/gitdrop).`
- `TRADEMARKS.md`: the license covers the code, not the brand. State that "GitDrop", "FoulFoxHacks" and their logos are trademarks of FoulFoxHacks. Forks may use the code, but must rename the product and remove the logos before distributing modified builds. Unmodified redistribution and nominative use ("compatible with GitDrop") are allowed.
- SPDX header on every source file: `// SPDX-License-Identifier: Apache-2.0` (or `#` / `<!-- -->` as appropriate).
- Set `license = "Apache-2.0"` in every `Cargo.toml` and `"license": "Apache-2.0"` in every `package.json`. Set the Tauri bundle `copyright`, `publisher` and `licenseFile` fields.
- `CONTRIBUTING.md` requires a **DCO sign-off** (`git commit -s`) on every contribution. Add a `dco` check in CI that fails unsigned PR commits. Sign your own commits with `-s`.
- Add `CODE_OF_CONDUCT.md` (Contributor Covenant 2.1), `SECURITY.md` (private vulnerability reporting through GitHub Security Advisories, supported versions, 90-day disclosure), and `PRIVACY.md` (no telemetry; GitDrop only contacts GitHub and endpoints the user configures).
- Dependency license gate: `cargo-deny` with `deny.toml` allowing only MIT, Apache-2.0, BSD-2/3-Clause, ISC, Zlib, Unicode-3.0 and MPL-2.0. Add `license-checker` (or equivalent) for npm. Generate `THIRD_PARTY_LICENSES.md` at release time and bundle it in the installer.

If the user later prefers a different license (MIT, AGPL-3.0, or source-available such as PolyForm/BSL), only `LICENSE`, the SPDX headers and the manifest fields change.

## 3. Software protections

**In the repository:**

- Use `.gitignore` covering Rust, Node, Tauri, OS files, `.env*`, `*.pem`, `*.key`, `*.pfx` and `*.p12`.
- Add a `.gitattributes` file to normalize line endings.
- Add a pre-commit secret scan using `gitleaks` (or a repo-local script if gitleaks is not installed) and run it in CI on every push and PR.
- Add `.github/CODEOWNERS` with `* @foulfoxhacks`.
- Add `.github/dependabot.yml` covering cargo, npm and github-actions, run weekly.
- Add `.github/workflows/codeql.yml` covering Rust and JavaScript/TypeScript.
- Add `.github/workflows/ci.yml` with fmt, clippy `-D warnings`, test, `cargo deny check`, `cargo audit`, `npm audit --audit-level=high`, lint, typecheck, build, gitleaks and DCO.
- Pin every GitHub Action to a full commit SHA. Set top-level `permissions: contents: read`, and widen permissions per job only where needed.

**On GitHub (apply with `gh api` after the first push, and report what succeeded):**

- Enable secret scanning, push protection, Dependabot alerts and security updates, and private vulnerability reporting.
- Protect `main` with a branch ruleset that requires PRs for outside contributors, requires the CI and CodeQL checks, blocks force-pushes and deletion, and requires linear history. Keep the owner able to push directly, so your auto-commits still land.
- Add a tag ruleset protecting `v*` from deletion and update.
- Set the repo description, homepage (`https://tools.foulfoxhacks.dev/gitdrop`) and topics: `git`, `github`, `tauri`, `rust`, `developer-tools`, `file-manager`.

**In the application:**

- Run Git through `std::process::Command` with separated arguments only. Never use shell strings. Validate refs and branch names.
- Canonicalize every path and confine it to the opened workspace root. Reject symlinks that escape the root.
- Write files atomically (temp file, fsync, rename). Delete to the OS recycle bin (`trash` crate), never with a hard delete.
- Store credentials only in the OS keychain (`keyring` crate). Use the GitHub OAuth **device flow** with a public client ID only, or reuse the `gh auth token` / Git credential helper. Never use a client secret.
- Scan for secrets before publishing (AWS, GitHub, Slack, Discord and Stripe key patterns, private keys, `.env`). Exclude matching files by default.
- Redact tokens and webhook URLs in all logs and exports.
- Keep a strict Tauri v2 capability allowlist: only the commands the UI uses, no `shell:allow-execute` for arbitrary programs. Set a strict CSP.
- Every destructive Git action needs a preview dialog and explicit confirmation. There is no force-push in the UI at all.
- **Releases:** generate SHA-256 checksums (`SHA256SUMS.txt`) for every artifact, a CycloneDX SBOM, and GitHub build provenance attestations (`actions/attest-build-provenance`). The Windows build is **not code-signed** unless a certificate is configured as a secret. Say so plainly in the README and release notes, and wire the workflow so it signs automatically once `WINDOWS_CERTIFICATE` and its password exist. Tauri updater artifacts are signed with a Tauri key stored only as a GitHub secret. If the secret is not present, skip the updater rather than shipping unsigned updates.

## 4. Stack and layout

Use Tauri v2, Rust, React, TypeScript, Vite, Tailwind, Lucide and SQLite (`rusqlite`, bundled). Shared Rust crates serve both the desktop app and the CLI.

```
apps/desktop/        Tauri v2 + React UI (src-tauri inside)
apps/web/            static landing/docs site -> Cloudflare
crates/gitdrop-core/ config, SQLite, events, errors, path safety
crates/gitdrop-git/  git CLI wrapper + porcelain v2 parser
crates/gitdrop-github/ REST client, device-flow auth, keychain
crates/gitdrop-security/ secret scanner, redaction
crates/gitdrop-notify/ webhook engine (Discord, Telegram, HTTPS, desktop)
crates/gitdrop-cli/  `gitdrop` binary (clap)
workers/webhook-relay/ optional Cloudflare Worker
docs/  scripts/  .github/
```

Palette: bg `#101319`, sidebar `#171A22`, surface `#202530`, accent `#8B7BDA` / hover `#A99AF7`, success `#48C9B0`, warning `#E7B968`, error `#E36D78`, text `#F0F1F6` / `#9BA3B4`, border `#303541`. Provide dark (default), light, system and high-contrast themes. Aim for a flat, restrained, professional look. Every control either works or is disabled with a tooltip explaining why. Show no fake data, ever.

## 5. Today's scope, in order (commit and push after each)

Finish each milestone fully before starting the next. If time runs out, ship what is done and list the rest honestly.

| # | Milestone | Done when |
|---|---|---|
| M0 | Repo bootstrap: licensing (§2), protections (§3), workspace skeleton, CI green | First push to `main`, CI passes, GitHub settings applied |
| M1 | **Explorer:** open folder, tree and list view, breadcrumbs, create/rename/move/copy/delete-to-trash, multi-select, search names, sort, hidden-file toggle, reveal in Explorer, copy path, text/code/Markdown/JSON/image preview, inspector panel | Works on a temp repo; path-safety tests pass |
| M2 | **Git engine:** detect git and identity, init, status (porcelain v2), stage/unstage per file, diff view, commit, log with detail, branches (create/checkout/delete-with-checks), fetch/pull/push, upstream, stash, tags, detached/diverged/conflict detection | Integration tests against temp repos and a local bare remote |
| M3 | **GitHub + one-click publish:** device-flow sign-in, keychain storage, account view, repo list and search, drag a folder in, detect project type, secret scan, suggest .gitignore and LFS, choose name, visibility and branch, preview files, init, commit, create repo (idempotent: reuse it if it already exists), set remote, push, verify, show URL | Mocked-API tests pass; manual run against a throwaway private repo **only if the user is signed in**, otherwise document it |
| M4 | **Notifications:** rules (trigger, repo, branch, destination), Discord, Telegram, HTTPS and native adapters, templates, payload preview, test-send to a local mock, delivery history, retries with exponential backoff, dedupe by event ID, redaction | Unit tests for formatting, retry and dedupe |
| M5 | **Ops timeline + CI view:** unified event list from local Git actions, GitHub Actions runs, PRs, issues and releases with filters; workflow run and job status and logs | Real data from the API, with empty and error states |
| M6 | **CLI:** `gitdrop status`, `init`, `commit`, `branch`, `clone`, `publish`, `sync`, `health`, `doctor`, `webhook test`, with `--json` and consistent exit codes | Arg-parsing and doctor tests pass |
| M7 | **Release v0.1.0:** NSIS installer (and MSI), CLI exe, icons, version info, README with screenshots, user guide, CHANGELOG | Tag pushed, release workflow green, assets on GitHub Releases |
| M8 | **Deploy web + relay** (§7) | Live URLs return 200 |

Stretch goals, only after M8: release wizard with changelog-from-commits, visual automation studio (versioned JSON schema, node editor), Unity/VRChat project detection with .gitignore and LFS presets, command palette, and a commit graph.

## 6. Release pipeline (`.github/workflows/release.yml`)

- Trigger: push of tag `v*`.
- Run on `windows-latest`, using `tauri-apps/tauri-action` pinned to a SHA. Build the NSIS and MSI installers, plus `gitdrop-cli.exe` (`cargo build --release -p gitdrop-cli`).
- Produce `SHA256SUMS.txt`, a CycloneDX SBOM, `THIRD_PARTY_LICENSES.md` and build provenance attestations.
- Create a GitHub Release with notes from `CHANGELOG.md`. Mark it as a prerelease while the version is `0.x`.
- Optional matrix jobs for `ubuntu-latest` and `macos-latest` may fail without blocking the release.
- Before tagging, also build locally (`npm run tauri build`) and confirm the installer exists. Report its path.

## 7. Cloudflare deploy (use `cf`, not Wrangler)

1. Run `cf whoami`. If you are not signed in, stop this milestone and tell the user to run `cf login`. Never ask the user for a token in chat.
2. **Website** (`apps/web`): a static Vite build deployed as a Worker with Static Assets. Route it to `tools.foulfoxhacks.dev/gitdrop*`, provided that zone exists in the account. Otherwise deploy to the `*.workers.dev` URL and report the DNS step that is still needed. The site has the download links (pointing to GitHub Releases), screenshots, docs, license and trademark notice, and the privacy statement.
3. **Webhook relay** (`workers/webhook-relay`): GitHub `X-Hub-Signature-256` HMAC verification with a constant-time compare, a 256 KB payload cap, dedupe by `X-GitHub-Delivery` (KV, 24 h TTL), per-IP rate limiting, and forwarding only to destinations stored as Worker secrets. It must **never** forward to arbitrary URLs from the request. Secrets are set with `cf` secret commands and never committed. Deploy it with routing disabled until the user configures a secret. Document free-tier limits.
4. Add a `deploy-web.yml` workflow that redeploys the site on pushes to `main` touching `apps/web/**`, using a `CLOUDFLARE_API_TOKEN` repo secret. If the secret is absent, the job skips and says so.

## 8. Testing rules

- Integration tests use `tempfile` repos and a local bare remote. They never touch real repositories.
- GitHub API tests use `wiremock` / `mockito`. Webhook tests use a local mock server.
- Frontend: Vitest + Testing Library for components, and one Playwright smoke test (launch, open a fixture folder, stage, commit) if time allows.
- Do not invent results. Report real command output.

## 9. Final report (print at the end, and save as `docs/BUILD_REPORT.md`, committed)

1. **Artifacts:** paths to the desktop exe, the NSIS/MSI installers and the CLI exe; version; the GitHub Release URL.
2. **Deployments:** website URL, relay URL, and what still needs DNS or secrets.
3. **Repository:** commits pushed (count and range), CI status links, and which GitHub protections were applied and which failed (with reasons).
4. **Quality:** tests run, passed and failed; clippy warnings; TypeScript errors; `cargo audit`, `cargo deny`, `npm audit` and gitleaks results.
5. **Features:** complete, partial and not started, one line each, with no inflation.
6. **Known limitations:** for example, unsigned Windows binaries, platforms not tested, or a GitHub OAuth App client ID that still needs registering.
7. **Exact next steps** for the user, as runnable commands.

**Final directive:** working software, honestly reported, committed and released today. Safety over feature count. Real over impressive.
