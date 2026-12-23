// SPDX-License-Identifier: Apache-2.0
// Working-tree changes: stage, diff, commit, conflicts, stash and sync.
import { useEffect, useMemo, useState } from "react";
import {
  Archive, ArrowDownToLine, ArrowUpFromLine, Check, CheckCheck, FileWarning, GitCommitHorizontal, GitMerge, Minus, Plus, RefreshCw, RotateCcw, Undo2, UserCog,
} from "lucide-react";
import { api, errText } from "../api";
import { useApp } from "../store";
import { Badge, Button, Checkbox, Empty, Field, Header, IconButton, Input, Modal, NeedsRepo, Panel, Skeleton, TextArea, confirmDialog } from "../components/ui";
import { DiffView } from "../components/widgets";
import { ago, cls } from "../lib/format";
import type { Identity, Stash, StatusEntry } from "../types";

function label(e: StatusEntry, staged: boolean) {
  if (e.conflicted) return { t: "C", tone: "text-err", name: "Conflict" };
  if (e.untracked) return { t: "U", tone: "text-ok", name: "Untracked" };
  const c = staged ? e.index : e.worktree;
  const names: Record<string, string> = { M: "Modified", A: "Added", D: "Deleted", R: "Renamed", C: "Copied", T: "Type changed" };
  return { t: c, tone: c === "D" ? "text-err" : c === "A" ? "text-ok" : "text-warn", name: names[c] ?? c };
}

export function SyncButtons() {
  const { root, status, run, bump } = useApp();
  if (!root || !status) return null;
  const branch = status.branch;
  const remote = status.upstream?.split("/")[0] ?? "origin";
  return (
    <>
      <Button size="sm" icon={RefreshCw} onClick={() => run("Fetching", () => api.fetch(root), { success: "Fetched" }).then(bump)}>Fetch</Button>
      <Button size="sm" icon={ArrowDownToLine} disabled={!status.upstream} title={status.upstream ? "Pull (fast-forward only)" : "No upstream branch"} onClick={async () => {
        const r = await run("Pulling", () => api.pull(root, "fast-forward-only"), { quiet: true });
        if (r) { bump(); return; }
        const ok = await confirmDialog({ title: "Fast-forward pull failed", body: "Your branch and the remote have diverged (or local changes block the pull). Rebase your local commits on top of the remote? GitDrop never force-pushes.", confirm: "Pull with rebase" });
        if (ok) await run("Pulling with rebase", () => api.pull(root, "rebase"), { success: "Pulled and rebased" });
        bump();
      }}>Pull{status.behind ? ` ${status.behind}` : ""}</Button>
      <Button size="sm" variant={status.ahead > 0 || !status.upstream ? "primary" : "secondary"} icon={ArrowUpFromLine} disabled={!branch || status.detached} title={status.detached ? "Check out a branch first" : undefined}
        onClick={() => run(`Pushing ${branch}`, () => api.push(root, remote, branch!, !status.upstream), { success: `Pushed ${branch}` }).then(bump)}>
        {status.upstream ? `Push${status.ahead ? ` ${status.ahead}` : ""}` : "Publish branch"}
      </Button>
    </>
  );
}

export function IdentityDialog({ open, onClose, root }: { open: boolean; onClose: () => void; root: string | null }) {
  const { run } = useApp();
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [global, setGlobal] = useState(true);
  useEffect(() => {
    if (open) api.identity(root).then((i: Identity) => { setName(i.name ?? i.globalName ?? ""); setEmail(i.email ?? i.globalEmail ?? ""); }).catch(() => {});
  }, [open]);
  return (
    <Modal open={open} onClose={onClose} title="Git identity" footer={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!name || !email.includes("@")} onClick={async () => { const r = await run("Saving identity", () => api.setIdentity(root, name, email, global), { success: "Identity saved" }); if (r !== undefined) onClose(); }}>Save</Button></>}>
      <div className="space-y-3">
        <p className="text-xs text-muted">Git records this name and email in every commit you make. Use your GitHub no-reply address if you want to keep your email private.</p>
        <Field label="Name"><Input value={name} onChange={(e) => setName(e.target.value)} /></Field>
        <Field label="Email"><Input value={email} onChange={(e) => setEmail(e.target.value)} placeholder="you@users.noreply.github.com" /></Field>
        <Checkbox checked={global} onChange={setGlobal} label="Use for all repositories (global)" disabled={!root} />
      </div>
    </Modal>
  );
}

export default function Changes() {
  const { active, root, status, run, bump, refreshStatus, mode, revision, toast } = useApp();
  const [selected, setSelected] = useState<{ path: string; staged: boolean } | null>(null);
  const [diff, setDiff] = useState<string | null>(null);
  const [summary, setSummary] = useState("");
  const [body, setBody] = useState("");
  const [committing, setCommitting] = useState(false);
  const [stashes, setStashes] = useState<Stash[]>([]);
  const [identityOpen, setIdentityOpen] = useState(false);
  const [identity, setIdentity] = useState<Identity | null>(null);

  useEffect(() => { if (root) { api.stashes(root).then(setStashes).catch(() => setStashes([])); api.identity(root).then(setIdentity).catch(() => {}); } }, [root, revision]);
  useEffect(() => {
    if (!root || !selected) { setDiff(null); return; }
    setDiff(null);
    api.diff(root, selected.path, selected.staged).then(setDiff).catch((e) => setDiff(`Could not load diff: ${errText(e)}`));
  }, [root, selected, status]);

  const lists = useMemo(() => {
    const e = status?.entries ?? [];
    return { conflicts: e.filter((x) => x.conflicted), staged: e.filter((x) => x.staged), unstaged: e.filter((x) => x.unstaged && !x.conflicted) };
  }, [status]);

  if (!active?.isRepo || !root) {
    return (
      <NeedsRepo>
        <Empty icon={GitCommitHorizontal} title="Not a Git repository" action={<Button variant="primary" onClick={() => run("Initializing", () => api.init(active!.root, "main"), { success: "Repository initialized" }).then(() => window.location.reload())}>Initialize repository</Button>}>
          {active ? `${active.name} is not tracked by Git yet.` : "Open a folder first."}
        </Empty>
      </NeedsRepo>
    );
  }
  if (!status) return <Skeleton rows={10} />;

  const act = async (label: string, fn: () => Promise<unknown>) => { await run(label, fn); await refreshStatus(); };
  const noIdentity = identity && !identity.name;

  const commit = async (allowSecrets = false) => {
    const message = body.trim() ? `${summary.trim()}\n\n${body.trim()}` : summary.trim();
    setCommitting(true);
    try {
      const r = await api.commit(root, message, allowSecrets);
      setSummary(""); setBody("");
      bump();
      toast({ kind: "success", title: `Committed ${r.sha.slice(0, 7)} on ${r.branch}` });
    } catch (e) {
      const msg = errText(e);
      if (msg.startsWith("SECRETS_DETECTED")) {
        const ok = await confirmDialog({
          title: "Possible secrets detected",
          body: <div><pre className="selectable max-h-48 overflow-auto whitespace-pre-wrap rounded bg-bg p-2 font-mono text-xs">{msg.replace("SECRETS_DETECTED\n", "")}</pre><p className="mt-2 text-xs">Committing secrets publishes them to everyone with access to the repository, and they stay in history. Unstage these files and add them to .gitignore instead.</p></div>,
          confirm: "Commit anyway",
          danger: true,
          requireText: "commit secrets",
        });
        if (ok) await commit(true);
      } else run("Commit", () => Promise.reject(msg));
    } finally {
      setCommitting(false);
    }
  };

  const discard = async (paths: string[]) => {
    const tracked = paths.filter((p) => !status.entries.find((e) => e.path === p)?.untracked);
    const untracked = paths.filter((p) => status.entries.find((e) => e.path === p)?.untracked);
    const preview = tracked.length === 1 ? await api.diff(root, tracked[0], false).catch(() => "") : "";
    const ok = await confirmDialog({
      title: `Discard changes to ${paths.length} file(s)?`,
      body: (
        <div className="space-y-2">
          <ul className="max-h-32 overflow-auto font-mono text-xs">{paths.map((p) => <li key={p}>{p}</li>)}</ul>
          {preview && <div className="max-h-56 overflow-auto rounded border border-line"><DiffView diff={preview} /></div>}
          <p className="text-xs text-warn">Changes to tracked files cannot be recovered. Untracked files are moved to the Recycle Bin.</p>
        </div>
      ),
      confirm: "Discard changes",
      danger: true,
    });
    if (!ok) return;
    const wsPrefix = active.root === root ? "" : null;
    if (tracked.length) await act("Discarding changes", () => api.discard(root, tracked));
    if (untracked.length && wsPrefix !== null) await act("Moving to Recycle Bin", () => api.trash(root, untracked));
    setSelected(null);
  };

  const row = (e: StatusEntry, staged: boolean) => {
    const l = label(e, staged);
    const sel = selected?.path === e.path && selected.staged === staged;
    return (
      <div key={`${staged}:${e.path}`} onClick={() => setSelected({ path: e.path, staged })} className={cls("group flex h-7 cursor-default items-center gap-2 px-3 text-[13px]", sel ? "bg-accent/20" : "hover:bg-surface2")}>
        <span className={cls("w-3 font-mono text-xs font-bold", l.tone)} title={l.name}>{l.t}</span>
        <span className="min-w-0 flex-1 truncate" title={e.origPath ? `${e.origPath} → ${e.path}` : e.path}>
          {e.path.includes("/") && <span className="text-muted">{e.path.slice(0, e.path.lastIndexOf("/") + 1)}</span>}
          {e.path.slice(e.path.lastIndexOf("/") + 1)}
        </span>
        <div className="hidden gap-0.5 group-hover:flex">
          {!staged && <IconButton icon={Undo2} label="Discard changes" onClick={(ev) => { ev.stopPropagation(); discard([e.path]); }} />}
          {staged ? (
            <IconButton icon={Minus} label="Unstage" onClick={(ev) => { ev.stopPropagation(); act("Unstaging", () => api.unstage(root, [e.path])); }} />
          ) : (
            <IconButton icon={Plus} label="Stage" onClick={(ev) => { ev.stopPropagation(); act("Staging", () => api.stage(root, [e.path])); }} />
          )}
        </div>
      </div>
    );
  };

  return (
    <div className="flex h-full flex-col">
      <Header
        title="Changes"
        subtitle={
          <span className="flex items-center gap-2">
            {status.detached ? <Badge tone="warn">detached HEAD</Badge> : <span>on <b className="text-fg">{status.branch}</b></span>}
            {status.upstream ? <span>↔ {status.upstream} · {status.ahead} ahead · {status.behind} behind</span> : <span>no upstream</span>}
            {status.ahead > 0 && status.behind > 0 && <Badge tone="warn">diverged</Badge>}
          </span>
        }
        actions={<SyncButtons />}
      />
      {noIdentity && (
        <div className="flex items-center justify-between gap-2 border-b border-warn/40 bg-warn/10 px-4 py-2 text-[13px] text-warn">
          <span>Git doesn't know who you are yet — commits need a name and email.</span>
          <Button size="sm" icon={UserCog} onClick={() => setIdentityOpen(true)}>Set identity</Button>
        </div>
      )}
      {status.merging && (
        <div className="flex items-center justify-between gap-2 border-b border-warn/40 bg-warn/10 px-4 py-2 text-[13px] text-warn">
          <span className="flex items-center gap-2"><GitMerge size={15} /> A merge is in progress. Resolve conflicts, then commit to finish it.</span>
          <Button size="sm" variant="danger" onClick={async () => { if (await confirmDialog({ title: "Abort merge?", body: "This returns the repository to the state before the merge started. Your merge resolutions will be lost.", confirm: "Abort merge", danger: true })) act("Aborting merge", () => api.mergeAbort(root)); }}>Abort merge</Button>
        </div>
      )}
      <div className="flex min-h-0 flex-1">
        <div className="flex w-[40%] min-w-72 max-w-[520px] flex-col border-r border-line">
          <div className="min-h-0 flex-1 overflow-auto">
            {lists.conflicts.length > 0 && (
              <section>
                <div className="flex items-center justify-between bg-err/10 px-3 py-1.5 text-xs font-semibold text-err"><span className="flex items-center gap-1"><FileWarning size={13} /> Conflicts ({lists.conflicts.length})</span></div>
                {lists.conflicts.map((e) => (
                  <div key={e.path} className="border-b border-line/50 px-3 py-2">
                    <button className="truncate text-left text-[13px] hover:underline" onClick={() => setSelected({ path: e.path, staged: false })}>{e.path}</button>
                    <div className="mt-1 flex flex-wrap gap-1">
                      <Button size="sm" onClick={() => act("Resolving", () => api.resolve(root, e.path, "ours"))}>Keep mine</Button>
                      <Button size="sm" onClick={() => act("Resolving", () => api.resolve(root, e.path, "theirs"))}>Take theirs</Button>
                      <Button size="sm" icon={Check} title="After editing the file to remove conflict markers" onClick={() => act("Marking resolved", () => api.resolve(root, e.path, "manual"))}>Mark resolved</Button>
                    </div>
                  </div>
                ))}
              </section>
            )}
            <section>
              <div className="flex items-center justify-between px-3 py-1.5 text-xs font-semibold text-muted">
                <span>Staged ({lists.staged.length})</span>
                {lists.staged.length > 0 && <button className="hover:text-fg" onClick={() => act("Unstaging all", () => api.unstage(root, lists.staged.map((e) => e.path)))}>Unstage all</button>}
              </div>
              {lists.staged.length === 0 && mode === "guided" && <div className="px-3 pb-2 text-xs text-muted">Stage files to include them in the next commit.</div>}
              {lists.staged.map((e) => row(e, true))}
            </section>
            <section className="mt-2">
              <div className="flex items-center justify-between px-3 py-1.5 text-xs font-semibold text-muted">
                <span>Changes ({lists.unstaged.length})</span>
                <span className="flex gap-3">
                  {lists.unstaged.length > 0 && <button className="hover:text-fg" onClick={() => discard(lists.unstaged.map((e) => e.path))}>Discard all</button>}
                  {lists.unstaged.length > 0 && <button className="hover:text-fg" onClick={() => act("Staging all", () => api.stageAll(root))}>Stage all</button>}
                </span>
              </div>
              {lists.unstaged.map((e) => row(e, false))}
            </section>
            {status.entries.length === 0 && <Empty icon={CheckCheck} title="Working tree clean">There are no uncommitted changes.</Empty>}
            <StashSection stashes={stashes} root={root} onChange={() => { bump(); }} dirty={status.entries.length > 0} />
          </div>
          <div className="space-y-2 border-t border-line p-3">
            <Input placeholder={mode === "guided" ? "Summary (e.g. Add login page)" : "Summary"} value={summary} maxLength={200} onChange={(e) => setSummary(e.target.value)}
              onKeyDown={(e) => { if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && summary.trim() && lists.staged.length) commit(); }} />
            <TextArea rows={3} placeholder="Description (optional)" value={body} onChange={(e) => setBody(e.target.value)} />
            <div className="flex items-center gap-2">
              <Button className="flex-1" variant="primary" icon={GitCommitHorizontal} loading={committing}
                disabled={!summary.trim() || lists.staged.length === 0 || lists.conflicts.length > 0}
                title={lists.conflicts.length ? "Resolve conflicts first" : lists.staged.length === 0 ? "Stage at least one file" : "Ctrl+Enter"}
                onClick={() => commit()}>
                Commit {lists.staged.length > 0 ? `${lists.staged.length} file(s)` : ""} to {status.branch ?? "HEAD"}
              </Button>
            </div>
            {summary.length > 72 && <div className="text-[11px] text-warn">Summaries over 72 characters are truncated in many tools.</div>}
          </div>
        </div>
        <div className="flex min-w-0 flex-1 flex-col">
          {selected ? (
            <>
              <div className="flex items-center justify-between border-b border-line px-3 py-1.5 text-[13px]">
                <span className="truncate font-mono text-xs">{selected.path} <span className="text-muted">({selected.staged ? "staged" : "working tree"})</span></span>
              </div>
              {diff === null ? <Skeleton /> : <DiffView diff={diff} className="min-h-0 flex-1" />}
            </>
          ) : (
            <Empty icon={RotateCcw} title="Select a file to see its changes">{mode === "guided" ? "Green lines were added, red lines were removed." : undefined}</Empty>
          )}
        </div>
      </div>
      <IdentityDialog open={identityOpen} onClose={() => { setIdentityOpen(false); api.identity(root).then(setIdentity); }} root={root} />
    </div>
  );
}

function StashSection({ stashes, root, onChange, dirty }: { stashes: Stash[]; root: string; onChange: () => void; dirty: boolean }) {
  const { run } = useApp();
  const [open, setOpen] = useState(false);
  const [msg, setMsg] = useState("");
  const [untracked, setUntracked] = useState(true);
  return (
    <Panel className="m-3" title={<span className="flex items-center gap-1.5"><Archive size={13} /> Stashes ({stashes.length})</span>}
      actions={<Button size="sm" disabled={!dirty} title={dirty ? "Set changes aside" : "Nothing to stash"} onClick={() => setOpen(true)}>Stash changes</Button>}>
      {stashes.length === 0 ? <div className="px-3 py-2 text-xs text-muted">Stashes let you set work aside and restore it later.</div> : stashes.map((s) => (
        <div key={s.sha} className="flex items-center gap-2 border-t border-line/50 px-3 py-1.5 text-[12px]">
          <span className="min-w-0 flex-1 truncate">{s.message}</span>
          <span className="text-muted">{ago(s.date * 1000)}</span>
          <Button size="sm" onClick={() => run("Applying stash", () => api.stashApply(root, s.index, false), { success: "Stash applied" }).then(onChange)}>Apply</Button>
          <Button size="sm" onClick={() => run("Restoring stash", () => api.stashApply(root, s.index, true), { success: "Stash restored" }).then(onChange)}>Pop</Button>
          <Button size="sm" variant="danger" onClick={async () => { if (await confirmDialog({ title: "Drop stash?", body: `“${s.message}” will be permanently deleted.`, confirm: "Drop", danger: true })) run("Dropping stash", () => api.stashDrop(root, s.index)).then(onChange); }}>Drop</Button>
        </div>
      ))}
      <Modal open={open} onClose={() => setOpen(false)} title="Stash changes" footer={<><Button onClick={() => setOpen(false)}>Cancel</Button><Button variant="primary" onClick={async () => { await run("Stashing", () => api.stashPush(root, msg, untracked), { success: "Changes stashed" }); setOpen(false); setMsg(""); onChange(); }}>Stash</Button></>}>
        <div className="space-y-3">
          <Field label="Message"><Input value={msg} onChange={(e) => setMsg(e.target.value)} placeholder="Work in progress" /></Field>
          <Checkbox checked={untracked} onChange={setUntracked} label="Include untracked files" />
        </div>
      </Modal>
    </Panel>
  );
}
