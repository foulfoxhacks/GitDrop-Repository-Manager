# Security Policy

## Supported versions

| Version | Supported |
| ------- | --------- |
| 0.1.x   | Yes       |
| < 0.1   | No        |

## Reporting a vulnerability

**Do not open a public issue for security problems.**

Report vulnerabilities privately through GitHub:
**Security tab → Report a vulnerability** at
https://github.com/foulfoxhacks/GitDrop-Repository-Manager/security/advisories/new

Please include:

- The affected version and operating system.
- Steps to reproduce, and a proof of concept if possible.
- The impact, for example credential exposure, path traversal or command injection.

What to expect:

- An acknowledgement within **5 days**.
- A fix or mitigation plan within **30 days** for confirmed high-severity issues.
- Coordinated disclosure no later than **90 days** after the report, or sooner once a fix ships.
- Credit in the advisory, unless you prefer to stay anonymous.

## Scope

**In scope:**

- The GitDrop desktop app.
- The `gitdrop` CLI.
- The webhook-relay Cloudflare Worker.
- The release pipeline.

**Out of scope:**

- Vulnerabilities in Git, GitHub, or Cloudflare themselves. Report those to their vendors.

## Security design summary

- Credentials are stored only in the operating system's credential vault (Windows Credential Manager, macOS Keychain, or Secret Service on Linux).
- Git is run with separated arguments and never through a shell string.
- File operations are confined to the opened workspace root, and symlink escapes are rejected.
- Deletes go to the recycle bin. Destructive Git operations need explicit confirmation, and there is no force-push.
- A secret scan runs before publishing, and detected secrets are excluded by default.
- There is no telemetry. See [PRIVACY.md](PRIVACY.md).
- Release artifacts ship with SHA-256 checksums, an SBOM, and GitHub build-provenance attestations.
