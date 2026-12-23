# Contributing to GitDrop

Thanks for helping. GitDrop is licensed under the [Apache License 2.0](LICENSE). By contributing, you agree that your contributions are licensed under the same terms.

## Developer Certificate of Origin (DCO)

Every commit must be signed off. This certifies that you wrote the change, or have the right to submit it, under the project license ([developercertificate.org](https://developercertificate.org/)):

```
git commit -s -m "feat: add thing"
```

This adds a `Signed-off-by: Your Name <you@example.com>` line. Pull requests that contain commits without a sign-off fail the `dco` check.

## Development setup

You need:

- Rust (stable), via `rustup`.
- Node.js 20 or newer, with npm.
- Git.
- **Windows only:** WebView2 (preinstalled on Windows 11) and the MSVC build tools.

```
npm install
npm run tauri dev      # run the desktop app
cargo run -p gitdrop-cli -- --help
```

## Before you open a pull request

These must all pass:

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm run lint
npm run typecheck
npm run test
npm run build
```

## Rules

- Add the SPDX header `SPDX-License-Identifier: Apache-2.0` to every new source file.
- Never run Git through a shell string. Use `gitdrop_git::Git`, which passes separated arguments.
- Route all file access through `gitdrop_core::paths::Workspace`, which enforces root confinement.
- Destructive operations need an explicit confirmation step in the UI.
- Never commit secrets. CI runs a secret scan on every push.
- New dependencies must use a license allowed in `deny.toml`.
- Use Conventional Commit messages (`feat:`, `fix:`, `docs:`, `chore:`, `ci:`, `test:`).

## Code of conduct

This project follows the [Code of Conduct](CODE_OF_CONDUCT.md).
