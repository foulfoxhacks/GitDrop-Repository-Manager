# Privacy

GitDrop is local-first software. **It collects no telemetry, analytics or crash reports.**

## What GitDrop talks to

| Destination | When | What is sent |
| --- | --- | --- |
| `api.github.com` / `github.com` | Only when you sign in or use GitHub features | Your OAuth token plus the API requests you trigger: listing repos, creating a repo, pushing |
| Git remotes you configure | When you fetch, pull, push or clone | Standard Git protocol traffic |
| Notification destinations you configure (Discord, Telegram, custom HTTPS) | Only for rules you create and enable | The event payload rendered from your template |
| Optional webhook relay (your own Cloudflare Worker) | Only if you deploy and configure it | GitHub webhook events that you route through it |

Nothing else leaves your machine.

## Stored locally

- **App settings, event history and notification rules:** stored in a SQLite database in your user data folder. On Windows this is `%APPDATA%\dev.foulfoxhacks.gitdrop`.
- **GitHub tokens and webhook secrets:** stored only in your OS credential vault, never in the database or log files.
- **Logs:** tokens and webhook URLs are redacted before anything is written.

## Removing your data

Uninstall GitDrop and delete the data folder above.
To remove stored credentials, use **Settings → Accounts → Sign out**, or delete the `gitdrop` entries in your OS credential manager.
