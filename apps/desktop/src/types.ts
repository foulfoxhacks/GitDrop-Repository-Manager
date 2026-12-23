// SPDX-License-Identifier: Apache-2.0
// Types mirroring the Rust command payloads.

export interface Entry { name: string; path: string; isDir: boolean; isSymlink: boolean; hidden: boolean; size: number; modified: number; ext: string }
export interface FileContent { path: string; encoding: string; content: string; truncated: boolean; size: number; modified: number; lineEnding: string }
export interface SearchHit { path: string; line: number; text: string }

export interface StatusEntry { path: string; origPath: string | null; index: string; worktree: string; staged: boolean; unstaged: boolean; untracked: boolean; conflicted: boolean }
export interface RepoStatus {
  branch: string | null; headOid: string | null; upstream: string | null; ahead: number; behind: number; detached: boolean; initial: boolean;
  entries: StatusEntry[]; merging: boolean; rebasing: boolean; cherryPicking: boolean; stashCount: number;
}
export interface Commit { sha: string; short: string; parents: string[]; author: string; email: string; date: number; refs: string[]; subject: string }
export interface FileChange { status: string; path: string }
export interface CommitDetail { commit: Commit; body: string; files: FileChange[]; stat: string }
export interface Branch { name: string; fullRef: string; remote: boolean; current: boolean; sha: string; upstream: string | null; ahead: number; behind: number; gone: boolean; date: number; subject: string }
export interface Remote { name: string; fetchUrl: string; pushUrl: string }
export interface Stash { index: number; sha: string; date: number; message: string }
export interface Tag { name: string; target: string; annotated: boolean; date: number; message: string }
export interface CmdOutput { command: string; code: number; stdout: string; stderr: string }
export interface Identity { name: string | null; email: string | null; globalName: string | null; globalEmail: string | null }
export interface FileGitInfo { status: StatusEntry | null; history: Commit[]; lfs: boolean; ignored: boolean }

export interface Task { id: string; label: string; program: string; args: string[]; group: string }
export interface ProjectInfo { kinds: string[]; labels: string[]; tasks: Task[]; hasReadme: boolean; hasLicense: boolean; hasGitignore: boolean }
export interface WorkspaceInfo { root: string; name: string; isRepo: boolean; repoRoot: string | null; project: ProjectInfo }
export interface RecentWorkspace { path: string; name: string; lastOpened: number; pinned: boolean }

export interface Diagnostic { id: string; severity: "error" | "warning" | "info"; title: string; detail: string; fix: string; action: string | null }
export interface HealthReport { score: number; diagnostics: Diagnostic[]; project: ProjectInfo }

export interface Finding { path: string; line: number; rule: string; description: string; excerpt: string }
export interface LargeFile { path: string; size: number }
export interface PublishPlan {
  path: string; suggestedName: string; project: ProjectInfo; isRepo: boolean; hasCommits: boolean; currentBranch: string | null;
  remotes: Remote[]; githubRemote: string | null; files: string[]; fileCount: number; totalBytes: number; findings: Finding[];
  suggestedExclusions: string[]; gitignoreSuggestion: string | null; lfs: { patterns: string[]; largeFiles: LargeFile[]; blockedFiles: LargeFile[] };
  lfsInstalled: boolean; identityOk: boolean; uncommitted: number;
}
export interface PublishOptions {
  path: string; owner: string; name: string; description: string | null; private: boolean; branch: string; gitignore: string | null;
  exclude: string[]; lfsPatterns: string[]; commitMessage: string; allowSecrets: boolean; org: string | null;
}
export interface PublishResult { htmlUrl: string; cloneUrl: string; branch: string; commit: string; repoExisted: boolean; remoteName: string; verified: boolean; log: string[] }

export interface Account { login: string; name: string | null; avatarUrl: string; htmlUrl: string; method: string }
export interface AccountsView { accounts: Account[]; active: string | null; ghCliAvailable: boolean; deviceFlowAvailable: boolean }
export interface DeviceCode { device_code: string; user_code: string; verification_uri: string; expires_in: number; interval: number }
export interface Slug { owner: string; name: string; remote: string }

// GitHub REST (snake_case)
export interface GhRepo {
  id: number; name: string; full_name: string; owner: { login: string }; private: boolean; html_url: string; clone_url: string; description: string | null;
  default_branch: string | null; fork: boolean; archived: boolean; stargazers_count: number; forks_count: number; open_issues_count: number;
  language: string | null; pushed_at: string | null; updated_at: string | null; license: { spdx_id: string | null } | null; topics: string[];
  permissions: { admin: boolean; push: boolean; pull: boolean } | null;
}
export interface GhLabel { name: string; color: string | null }
export interface GhIssue { number: number; title: string; state: string; html_url: string; user: { login: string } | null; labels: GhLabel[]; comments: number; created_at: string; updated_at: string }
export interface GhPull {
  number: number; title: string; state: string; html_url: string; user: { login: string } | null; draft: boolean; merged_at: string | null;
  created_at: string; updated_at: string; head: { ref: string; sha: string }; base: { ref: string; sha: string }; requested_reviewers: { login: string }[]; labels: GhLabel[];
}
export interface GhReview { id: number; user: { login: string } | null; state: string; submitted_at: string | null }
export interface GhContent { name: string; path: string; type: string; size: number; html_url: string | null; download_url: string | null; content: string | null; encoding: string | null }
export interface GhWorkflow { id: number; name: string; path: string; state: string; html_url: string }
export interface GhRun {
  id: number; name: string | null; display_title: string | null; head_branch: string | null; head_sha: string; event: string; status: string | null;
  conclusion: string | null; workflow_id: number; run_number: number; run_attempt: number; html_url: string; created_at: string; updated_at: string; actor: { login: string } | null;
}
export interface GhStep { name: string; status: string; conclusion: string | null; number: number }
export interface GhJob { id: number; name: string; status: string; conclusion: string | null; started_at: string | null; completed_at: string | null; html_url: string | null; steps: GhStep[] }
export interface GhArtifact { id: number; name: string; size_in_bytes: number; expired: boolean; archive_download_url: string }
export interface GhAsset { id: number; name: string; size: number; download_count: number; browser_download_url: string }
export interface GhRelease { id: number; tag_name: string; name: string | null; body: string | null; draft: boolean; prerelease: boolean; html_url: string; created_at: string; published_at: string | null; assets: GhAsset[] }
export interface RateLimit { limit: number | null; remaining: number | null; reset: number | null }

export interface EventRecord { id: string; ts: number; kind: string; repo: string; branch: string; source: string; status: string; refId: string; message: string; detail: string }
export interface EventFilter { repo?: string; kindPrefix?: string; branch?: string; status?: string; source?: string; since?: number; limit?: number }
export interface DeliveryRecord { id: string; eventId: string; ruleId: string; destination: string; status: string; attempts: number; ts: number; responseCode: number | null; error: string; payload: string }

export type Destination =
  | { type: "discord"; urlSecret: string }
  | { type: "telegram"; tokenSecret: string; chatId: string }
  | { type: "webhook"; urlSecret: string; signingSecret: string | null }
  | { type: "desktop" };
export interface RetryPolicy { maxAttempts: number; baseDelayMs: number; maxDelayMs: number; timeoutMs: number }
export interface Rule { id: string; name: string; enabled: boolean; triggers: string[]; repos: string[]; branches: string[]; sources: string[]; destination: Destination; template: string | null; retry: RetryPolicy }
export interface RuleView { rule: Rule; secretsSet: string[] }
export interface Trigger { id: string; label: string }
export interface Prepared { displayUrl: string; body: unknown; text: string }

export interface WfNode { id: string; kind: string; label: string; config: Record<string, any>; next: string | null; onFailure: string | null; retries: number; x: number; y: number }
export interface Workflow {
  schema: string; id: string; name: string; enabled: boolean; trusted: boolean;
  trigger: { kinds: string[]; repos: string[]; branches: string[] }; start: string; nodes: WfNode[]; timeoutMs: number; maxSteps: number;
}
export interface StepLog { nodeId: string; label: string; kind: string; status: string; output: string; attempts: number; started: number; ended: number }
export interface Execution { id: string; workflowId: string; workflowName: string; eventId: string; status: string; started: number; ended: number; steps: StepLog[]; error: string }

export interface TasksView { trusted: boolean; detected: Task[]; custom: Task[] }
export interface ChangelogDraft { from: string | null; suggestedVersion: string; markdown: string; commitCount: number }
export interface AppInfo { version: string; dataDir: string; os: string }
