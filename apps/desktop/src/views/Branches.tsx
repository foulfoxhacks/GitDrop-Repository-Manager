// SPDX-License-Identifier: Apache-2.0
// Branches, remotes and tags.
import { useEffect, useState } from "react";
import { Cloud, GitBranch, GitMerge, Pencil, Plus, Tag, Trash2, UploadCloud } from "lucide-react";
import { api, errText } from "../api";
import { useApp } from "../store";
import { Badge, Button, Checkbox, Empty, ErrorBox, Field, Header, IconButton, Input, Modal, NeedsRepo, Skeleton, Tabs, confirmDialog, promptDialog } from "../components/ui";
import { SyncButtons } from "./Changes";
import { ago } from "../lib/format";
import type { Branch, Remote, Tag as TagT } from "../types";

const branchNameError = (v: string) => (!v.trim() ? null : /\s|\.\.|~|\^|:|\?|\*|\[|\\|@\{|^-|\/$|\.lock$|^\./.test(v) ? "Not a valid branch name" : null);

export default function Branches() {
  const { active, root, revision, run, bump, status } = useApp();
  const [tab, setTab] = useState<"branches" | "remotes" | "tags">("branches");
  const [branches, setBranches] = useState<Branch[] | null>(null);
  const [remotes, setRemotes] = useState<Remote[]>([]);
  const [tags, setTags] = useState<TagT[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [newOpen, setNewOpen] = useState(false);
  const [remoteOpen, setRemoteOpen] = useState<Remote | "new" | null>(null);
  const [tagOpen, setTagOpen] = useState(false);

  const load = async () => {
    if (!root) return;
    try {
      setError(null);
      const [b, r, t] = await Promise.all([api.branches(root), api.remotes(root), api.tags(root)]);
      setBranches(b); setRemotes(r); setTags(t);
    } catch (e) {
      setError(errText(e));
      setBranches([]);
    }
  };
  useEffect(() => { load(); }, [root, revision]);

  if (!active?.isRepo || !root) return <NeedsRepo />;
  const dirty = (status?.entries.length ?? 0) > 0;

  const checkout = async (b: Branch) => {
    if (dirty && !(await confirmDialog({ title: "You have uncommitted changes", body: "Git will carry your changes to the other branch when possible, and stop if they conflict. Consider committing or stashing first.", confirm: "Switch anyway" }))) return;
    await run(`Switching to ${b.name}`, () => api.checkout(root, b.name), { success: `Switched to ${b.remote ? b.name.split("/").slice(1).join("/") : b.name}` });
    bump();
  };

  const del = async (b: Branch) => {
    const unmerged = b.ahead > 0;
    const ok = await confirmDialog({
      title: `Delete branch ${b.name}?`,
      body: <div>This deletes the local branch only. {b.upstream && <>The remote branch <b>{b.upstream}</b> is not touched.</>}{unmerged && <p className="mt-2 text-warn">This branch has {b.ahead} commit(s) not on its upstream. Git refuses unless they're merged elsewhere.</p>}</div>,
      confirm: "Delete branch",
      danger: true,
    });
    if (!ok) return;
    const r = await run("Deleting branch", () => api.deleteBranch(root, b.name, false), { quiet: true });
    if (r === undefined) {
      const force = await confirmDialog({ title: "Branch is not fully merged", body: `Deleting ${b.name} will lose commits that exist only on it. You can recover them with the reflog for a while, but this is hard to undo.`, confirm: "Delete anyway", danger: true, requireText: b.name });
      if (force) await run("Force-deleting branch", () => api.deleteBranch(root, b.name, true), { success: `Deleted ${b.name}` });
    }
    bump();
  };

  const merge = async (b: Branch) => {
    if (!(await confirmDialog({ title: `Merge ${b.name} into ${status?.branch}?`, body: "If there are conflicts, GitDrop will show them in the Changes view so you can resolve or abort.", confirm: "Merge" }))) return;
    const r = await run("Merging", () => api.merge(root, b.name), { quiet: true });
    if (r) run(r.code === 0 ? "Merged" : "Merge", async () => r, { success: r.code === 0 ? `Merged ${b.name}` : undefined });
    else run("Merge", () => Promise.reject("Merge stopped with conflicts — open Changes to resolve them."));
    bump();
  };

  const local = (branches ?? []).filter((b) => !b.remote);
  const remote = (branches ?? []).filter((b) => b.remote && !b.name.endsWith("/HEAD"));

  const branchRow = (b: Branch) => (
    <div key={b.fullRef} className="group flex items-center gap-3 border-b border-line/50 px-4 py-2 text-[13px]">
      <GitBranch size={14} className={b.current ? "text-accent" : "text-muted"} />
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2">
          <span className="truncate font-medium">{b.name}</span>
          {b.current && <Badge tone="accent">current</Badge>}
          {b.gone && <Badge tone="warn">upstream gone</Badge>}
          {b.upstream && !b.gone && <span className="text-xs text-muted">↔ {b.upstream} {b.ahead > 0 && `↑${b.ahead}`} {b.behind > 0 && `↓${b.behind}`}</span>}
        </div>
        <div className="truncate text-xs text-muted">{b.subject} · {ago(b.date * 1000)} · <span className="font-mono">{b.sha.slice(0, 7)}</span></div>
      </div>
      <div className="flex gap-1 opacity-0 group-hover:opacity-100">
        {!b.current && <Button size="sm" onClick={() => checkout(b)}>{b.remote ? "Check out" : "Switch"}</Button>}
        {!b.current && !b.remote && status?.branch && <Button size="sm" icon={GitMerge} onClick={() => merge(b)}>Merge into {status.branch}</Button>}
        {!b.remote && !b.upstream && remotes.length > 0 && <Button size="sm" icon={UploadCloud} onClick={() => run(`Pushing ${b.name}`, () => api.push(root, remotes[0].name, b.name, true), { success: `Published ${b.name}` }).then(bump)}>Publish</Button>}
        {!b.current && !b.remote && <IconButton icon={Trash2} label="Delete branch" onClick={() => del(b)} />}
      </div>
    </div>
  );

  return (
    <div className="flex h-full flex-col">
      <Header title="Branches & Remotes" subtitle={status?.branch ? `On ${status.branch}` : status?.detached ? "Detached HEAD" : undefined}
        actions={<><SyncButtons /><Button size="sm" variant="primary" icon={Plus} onClick={() => setNewOpen(true)}>New branch</Button></>} />
      <Tabs tabs={[{ id: "branches" as const, label: "Branches", count: local.length }, { id: "remotes" as const, label: "Remotes", count: remotes.length }, { id: "tags" as const, label: "Tags", count: tags.length }]} value={tab} onChange={setTab} />
      {error && <ErrorBox error={error} onRetry={load} />}
      <div className="min-h-0 flex-1 overflow-auto">
        {branches === null ? <Skeleton rows={8} /> : tab === "branches" ? (
          <>
            <div className="px-4 pb-1 pt-3 text-xs font-semibold uppercase tracking-wide text-muted">Local</div>
            {local.length === 0 ? <div className="px-4 text-xs text-muted">No branches yet — make a commit first.</div> : local.map(branchRow)}
            {remote.length > 0 && <div className="px-4 pb-1 pt-4 text-xs font-semibold uppercase tracking-wide text-muted">Remote</div>}
            {remote.map(branchRow)}
          </>
        ) : tab === "remotes" ? (
          <div className="p-4">
            <div className="mb-3 flex justify-end"><Button size="sm" icon={Plus} onClick={() => setRemoteOpen("new")}>Add remote</Button></div>
            {remotes.length === 0 ? <Empty icon={Cloud} title="No remotes">Use Publish to create a GitHub repository, or add an existing remote URL.</Empty> : remotes.map((r) => (
              <div key={r.name} className="group flex items-center gap-3 border-b border-line/50 py-2 text-[13px]">
                <Cloud size={14} className="text-muted" />
                <div className="min-w-0 flex-1"><div className="font-medium">{r.name}</div><div className="selectable truncate font-mono text-xs text-muted">{r.fetchUrl}</div></div>
                <Button size="sm" onClick={() => run(`Fetching ${r.name}`, () => api.fetch(root, r.name), { success: `Fetched ${r.name}` }).then(bump)}>Fetch</Button>
                <IconButton icon={Pencil} label="Edit URL" onClick={() => setRemoteOpen(r)} />
                <IconButton icon={Trash2} label="Remove remote" onClick={async () => {
                  if (await confirmDialog({ title: `Remove remote ${r.name}?`, body: "Only the local reference is removed. Nothing on the server is deleted.", confirm: "Remove", danger: true })) { await run("Removing remote", () => api.removeRemote(root, r.name)); bump(); }
                }} />
              </div>
            ))}
          </div>
        ) : (
          <div className="p-4">
            <div className="mb-3 flex justify-end"><Button size="sm" icon={Plus} onClick={() => setTagOpen(true)}>New tag</Button></div>
            {tags.length === 0 ? <Empty icon={Tag} title="No tags">Tags mark release points such as v1.0.0.</Empty> : tags.map((t) => (
              <div key={t.name} className="group flex items-center gap-3 border-b border-line/50 py-2 text-[13px]">
                <Tag size={14} className="text-warn" />
                <div className="min-w-0 flex-1"><div className="font-medium">{t.name} {t.annotated && <Badge>annotated</Badge>}</div><div className="truncate text-xs text-muted">{t.message || t.target.slice(0, 7)} · {t.date ? ago(t.date * 1000) : ""}</div></div>
                {remotes.length > 0 && <Button size="sm" icon={UploadCloud} onClick={() => run(`Pushing tag ${t.name}`, () => api.pushTag(root, remotes[0].name, t.name), { success: `Pushed ${t.name}` })}>Push</Button>}
              </div>
            ))}
          </div>
        )}
      </div>
      <NewBranchDialog open={newOpen} onClose={() => setNewOpen(false)} branches={branches ?? []} />
      <RemoteDialog value={remoteOpen} onClose={() => setRemoteOpen(null)} />
      <TagDialog open={tagOpen} onClose={() => setTagOpen(false)} />
    </div>
  );
}

function NewBranchDialog({ open, onClose, branches }: { open: boolean; onClose: () => void; branches: Branch[] }) {
  const { root, run, bump, status } = useApp();
  const [name, setName] = useState("");
  const [start, setStart] = useState("");
  const [checkout, setCheckout] = useState(true);
  useEffect(() => { if (open) { setName(""); setStart(""); } }, [open]);
  const err = branchNameError(name) ?? (branches.some((b) => b.name === name) ? "A branch with this name already exists" : null);
  return (
    <Modal open={open} onClose={onClose} title="New branch" footer={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!name.trim() || !!err} onClick={async () => {
      const r = await run("Creating branch", () => api.createBranch(root!, name.trim(), start || null, checkout), { success: `Created ${name}` });
      if (r !== undefined) { onClose(); bump(); }
    }}>Create</Button></>}>
      <div className="space-y-3">
        <Field label="Name" hint={err ? <span className="text-err">{err}</span> : "e.g. feature/login-page"}><Input value={name} onChange={(e) => setName(e.target.value)} /></Field>
        <Field label="Start from">
          <select className="h-8 w-full rounded-md border border-line bg-bg px-2 text-[13px]" value={start} onChange={(e) => setStart(e.target.value)}>
            <option value="">Current ({status?.branch ?? "HEAD"})</option>
            {branches.filter((b) => !b.current).map((b) => <option key={b.fullRef} value={b.name}>{b.name}</option>)}
          </select>
        </Field>
        <Checkbox checked={checkout} onChange={setCheckout} label="Switch to the new branch" />
      </div>
    </Modal>
  );
}

function RemoteDialog({ value, onClose }: { value: Remote | "new" | null; onClose: () => void }) {
  const { root, run, bump } = useApp();
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  useEffect(() => {
    if (value === "new") { setName("origin"); setUrl(""); }
    else if (value) { setName(value.name); setUrl(value.fetchUrl); }
  }, [value]);
  const isNew = value === "new";
  const valid = /^(https:\/\/|ssh:\/\/|git@)[^\s]+$/.test(url.trim());
  return (
    <Modal open={!!value} onClose={onClose} title={isNew ? "Add remote" : `Edit remote ${name}`} footer={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!name || !valid} onClick={async () => {
      const r = await run("Saving remote", () => (isNew ? api.addRemote(root!, name, url.trim()) : api.setRemoteUrl(root!, name, url.trim())), { success: "Remote saved" });
      if (r !== undefined) { onClose(); bump(); }
    }}>Save</Button></>}>
      <div className="space-y-3">
        <Field label="Name"><Input value={name} disabled={!isNew} onChange={(e) => setName(e.target.value)} /></Field>
        <Field label="URL" hint={url && !valid ? <span className="text-err">Use an https://, ssh:// or git@ URL</span> : "https://github.com/owner/repo.git"}><Input value={url} onChange={(e) => setUrl(e.target.value)} /></Field>
      </div>
    </Modal>
  );
}

function TagDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { root, run, bump } = useApp();
  const [name, setName] = useState("");
  const [msg, setMsg] = useState("");
  useEffect(() => { if (open) { setName(""); setMsg(""); } }, [open]);
  return (
    <Modal open={open} onClose={onClose} title="New tag on HEAD" footer={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!name.trim() || /\s/.test(name)} onClick={async () => {
      const r = await run("Creating tag", () => api.createTag(root!, name.trim(), msg.trim() || null, null), { success: `Tag ${name} created` });
      if (r !== undefined) { onClose(); bump(); }
    }}>Create</Button></>}>
      <div className="space-y-3">
        <Field label="Tag name"><Input value={name} placeholder="v1.0.0" onChange={(e) => setName(e.target.value)} /></Field>
        <Field label="Message (creates an annotated tag)"><Input value={msg} onChange={(e) => setMsg(e.target.value)} /></Field>
      </div>
    </Modal>
  );
}

export { promptDialog };
