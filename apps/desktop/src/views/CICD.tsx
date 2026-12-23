// SPDX-License-Identifier: Apache-2.0
// GitHub Actions runs, jobs, logs and artifacts, plus the release wizard.
import { useEffect, useMemo, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Ban, CheckCircle2, CircleAlert, CircleDashed, Clock, ExternalLink, FileUp, Loader2, Package, Play, RefreshCw, Rocket, RotateCcw, Tag, XCircle } from "lucide-react";
import { api, errText } from "../api";
import { useApp } from "../store";
import { Badge, Button, Checkbox, Empty, ErrorBox, Field, Header, IconButton, Input, Modal, Panel, Select, Skeleton, Tabs, TextArea, confirmDialog } from "../components/ui";
import { Markdown } from "../components/widgets";
import { useSlug } from "./GitHub";
import { agoIso, bytes, cls, stripAnsi } from "../lib/format";
import type { ChangelogDraft, GhArtifact, GhJob, GhRelease, GhRun, GhWorkflow } from "../types";

export function RunIcon({ status, conclusion, size = 15 }: { status: string | null; conclusion: string | null; size?: number }) {
  if (status && status !== "completed") return status === "queued" || status === "waiting" || status === "pending" ? <Clock size={size} className="shrink-0 text-warn" /> : <Loader2 size={size} className="shrink-0 animate-spin text-warn" />;
  if (conclusion === "success") return <CheckCircle2 size={size} className="shrink-0 text-ok" />;
  if (conclusion === "failure" || conclusion === "timed_out" || conclusion === "startup_failure") return <XCircle size={size} className="shrink-0 text-err" />;
  if (conclusion === "cancelled") return <Ban size={size} className="shrink-0 text-muted" />;
  return <CircleDashed size={size} className="shrink-0 text-muted" />;
}

export default function CICD() {
  const { accounts, setView, active } = useApp();
  const { slug, loading } = useSlug();
  const [tab, setTab] = useState<"runs" | "workflows" | "releases">("runs");
  if (!accounts?.active) return <div className="h-full"><Header title="CI/CD & Releases" /><Empty icon={Rocket} title="Connect GitHub" action={<Button variant="primary" onClick={() => setView("settings")}>Connect account</Button>}>Sign in to see workflow runs and manage releases.</Empty></div>;
  if (loading) return <Skeleton rows={8} />;
  if (!slug) return <div className="h-full"><Header title="CI/CD & Releases" /><Empty icon={Rocket} title="No GitHub remote" action={active ? <Button variant="primary" onClick={() => setView("publish")}>Publish to GitHub</Button> : undefined}>This workspace isn't linked to a GitHub repository yet.</Empty></div>;
  return (
    <div className="flex h-full flex-col">
      <Header title="CI/CD & Releases" subtitle={`${slug.owner}/${slug.name}`} actions={<Button size="sm" icon={ExternalLink} onClick={() => openUrl(`https://github.com/${slug.owner}/${slug.name}/actions`)}>Actions on GitHub</Button>} />
      <Tabs tabs={[{ id: "runs" as const, label: "Runs" }, { id: "workflows" as const, label: "Workflows" }, { id: "releases" as const, label: "Releases" }]} value={tab} onChange={setTab} />
      <div className="min-h-0 flex-1">
        {tab === "runs" ? <Runs owner={slug.owner} name={slug.name} /> : tab === "workflows" ? <Workflows owner={slug.owner} name={slug.name} /> : <Releases owner={slug.owner} name={slug.name} />}
      </div>
    </div>
  );
}

function Runs({ owner, name }: { owner: string; name: string }) {
  const { status, run, root } = useApp();
  const [runs, setRuns] = useState<GhRun[] | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [branchOnly, setBranchOnly] = useState(false);
  const [sel, setSel] = useState<GhRun | null>(null);
  const load = () => {
    setErr(null);
    api.ghRuns(owner, name, branchOnly ? status?.branch ?? null : null).then((r) => { setRuns(r); setSel((s) => (s ? r.find((x) => x.id === s.id) ?? s : s)); }).catch((e) => { setErr(errText(e)); setRuns([]); });
    if (root) api.ghSyncEvents(root).catch(() => {});
  };
  useEffect(load, [owner, name, branchOnly]);
  // Refresh while something is running (only then), every 15 s.
  const anyRunning = runs?.some((r) => r.status !== "completed");
  useEffect(() => {
    if (!anyRunning) return;
    const t = setInterval(load, 15000);
    return () => clearInterval(t);
  }, [anyRunning, branchOnly]);
  return (
    <div className="flex h-full">
      <div className="flex w-[46%] min-w-80 flex-col border-r border-line">
        <div className="flex items-center gap-2 border-b border-line px-3 py-1.5">
          <Checkbox checked={branchOnly} onChange={setBranchOnly} label={`Only ${status?.branch ?? "current branch"}`} disabled={!status?.branch} />
          <div className="flex-1" />
          <IconButton icon={RefreshCw} label="Refresh" onClick={load} />
        </div>
        {err && <ErrorBox error={err} onRetry={load} />}
        <div className="min-h-0 flex-1 overflow-auto">
          {runs === null ? <Skeleton rows={10} /> : runs.length === 0 ? <Empty icon={Rocket} title="No workflow runs">Add a workflow under .github/workflows to start using GitHub Actions.</Empty> : runs.map((r) => (
            <button key={r.id} onClick={() => setSel(r)} className={cls("flex w-full items-start gap-2 border-b border-line/50 px-3 py-2 text-left text-[13px]", sel?.id === r.id ? "bg-accent/15" : "hover:bg-surface2")}>
              <RunIcon status={r.status} conclusion={r.conclusion} />
              <div className="min-w-0 flex-1">
                <div className="truncate font-medium">{r.display_title ?? r.name}</div>
                <div className="truncate text-xs text-muted">{r.name} #{r.run_number}{r.run_attempt > 1 && ` (attempt ${r.run_attempt})`} · {r.head_branch} · {r.event} · {agoIso(r.created_at)}</div>
              </div>
            </button>
          ))}
        </div>
      </div>
      <div className="min-w-0 flex-1">{sel ? <RunDetail key={sel.id} owner={owner} name={name} r={sel} onChange={load} run={run} /> : <Empty icon={Rocket} title="Select a run">See its jobs, steps, logs and artifacts.</Empty>}</div>
    </div>
  );
}

function RunDetail({ owner, name, r, onChange, run }: { owner: string; name: string; r: GhRun; onChange: () => void; run: ReturnType<typeof useApp>["run"] }) {
  const [jobs, setJobs] = useState<GhJob[] | null>(null);
  const [artifacts, setArtifacts] = useState<GhArtifact[]>([]);
  const [log, setLog] = useState<{ job: GhJob; text: string } | null>(null);
  const [err, setErr] = useState<string | null>(null);
  useEffect(() => {
    api.ghJobs(owner, name, r.id).then(setJobs).catch((e) => { setErr(errText(e)); setJobs([]); });
    api.ghArtifacts(owner, name, r.id).then(setArtifacts).catch(() => {});
  }, [r.id, r.status]);
  const running = r.status !== "completed";
  const failedLines = useMemo(() => {
    if (!log) return [];
    return log.text.split("\n").map((l, i) => ({ l: stripAnsi(l), i })).filter((x) => /##\[error\]|error(:|\[)|failed|panicked/i.test(x.l)).slice(0, 50);
  }, [log]);
  return (
    <div className="flex h-full flex-col">
      <div className="space-y-1 border-b border-line p-3">
        <div className="flex items-center gap-2 font-semibold"><RunIcon status={r.status} conclusion={r.conclusion} />{r.display_title ?? r.name}</div>
        <div className="text-xs text-muted">{r.name} #{r.run_number} · {r.head_branch} @ <span className="font-mono">{r.head_sha.slice(0, 7)}</span> · by {r.actor?.login} · {r.conclusion ?? r.status}</div>
        <div className="flex flex-wrap gap-1 pt-1">
          {running ? (
            <Button size="sm" variant="danger" icon={Ban} onClick={async () => { if (await confirmDialog({ title: "Cancel this run?", body: "Running jobs are stopped.", confirm: "Cancel run", danger: true })) { await run("Cancelling run", () => api.ghCancelRun(owner, name, r.id), { success: "Cancellation requested" }); onChange(); } }}>Cancel</Button>
          ) : (
            <>
              <Button size="sm" icon={RotateCcw} onClick={() => run("Re-running", () => api.ghRerun(owner, name, r.id, false), { success: "Re-run requested" }).then(onChange)}>Re-run all</Button>
              {r.conclusion === "failure" && <Button size="sm" icon={RotateCcw} onClick={() => run("Re-running failed jobs", () => api.ghRerun(owner, name, r.id, true), { success: "Re-run of failed jobs requested" }).then(onChange)}>Re-run failed</Button>}
            </>
          )}
          <Button size="sm" icon={ExternalLink} onClick={() => openUrl(r.html_url)}>GitHub</Button>
        </div>
      </div>
      {err && <ErrorBox error={err} />}
      <div className="min-h-0 flex-1 overflow-auto">
        {log ? (
          <div className="flex h-full flex-col">
            <div className="flex items-center justify-between border-b border-line px-3 py-1.5 text-[12px]"><span className="font-medium">{log.job.name} — log</span><Button size="sm" variant="ghost" onClick={() => setLog(null)}>Back to jobs</Button></div>
            {failedLines.length > 0 && (
              <div className="max-h-36 overflow-auto border-b border-line bg-err/5 px-3 py-1.5 font-mono text-[11px] text-err">
                {failedLines.map((x) => <div key={x.i} className="truncate">L{x.i + 1}: {x.l}</div>)}
              </div>
            )}
            <pre className="selectable min-h-0 flex-1 overflow-auto p-3 font-mono text-[11px] leading-4">{stripAnsi(log.text).slice(-400000)}</pre>
          </div>
        ) : jobs === null ? <Skeleton /> : (
          <div className="space-y-3 p-3">
            {jobs.map((j) => (
              <Panel key={j.id} title={<span className="flex items-center gap-1.5"><RunIcon status={j.status} conclusion={j.conclusion} size={13} />{j.name}</span>}
                actions={<Button size="sm" disabled={j.status !== "completed"} title={j.status !== "completed" ? "Logs are available when the job finishes" : undefined}
                  onClick={() => run("Loading log", () => api.ghJobLog(owner, name, j.id)).then((t) => t !== undefined && setLog({ job: j, text: t }))}>View log</Button>}>
                <div className="py-1">
                  {j.steps.map((s) => (
                    <div key={s.number} className="flex items-center gap-2 px-3 py-0.5 text-[12px]"><RunIcon status={s.status} conclusion={s.conclusion} size={12} /><span className="truncate">{s.name}</span></div>
                  ))}
                </div>
              </Panel>
            ))}
            {artifacts.length > 0 && (
              <Panel title={<span className="flex items-center gap-1.5"><Package size={13} /> Artifacts</span>}>
                {artifacts.map((a) => (
                  <div key={a.id} className="flex items-center gap-2 border-t border-line/50 px-3 py-1.5 text-[12px] first:border-0">
                    <span className="flex-1 truncate">{a.name}</span><span className="text-muted">{bytes(a.size_in_bytes)}</span>
                    {a.expired ? <Badge>expired</Badge> : <Button size="sm" icon={ExternalLink} onClick={() => openUrl(`https://github.com/${owner}/${name}/actions/runs/${r.id}`)}>Download on GitHub</Button>}
                  </div>
                ))}
              </Panel>
            )}
          </div>
        )}
      </div>
    </div>
  );
}

function Workflows({ owner, name }: { owner: string; name: string }) {
  const { run, status } = useApp();
  const [wfs, setWfs] = useState<GhWorkflow[] | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const load = () => { setErr(null); api.ghWorkflows(owner, name).then(setWfs).catch((e) => { setErr(errText(e)); setWfs([]); }); };
  useEffect(load, [owner, name]);
  return (
    <div className="h-full overflow-auto">
      {err && <ErrorBox error={err} onRetry={load} />}
      {wfs === null ? <Skeleton /> : wfs.length === 0 ? <Empty icon={Rocket} title="No workflows">Create .github/workflows/ci.yml to get started.</Empty> : wfs.map((w) => (
        <div key={w.id} className="flex items-center gap-3 border-b border-line/50 px-4 py-2.5 text-[13px]">
          <div className="min-w-0 flex-1"><div className="font-medium">{w.name}</div><div className="font-mono text-xs text-muted">{w.path}</div></div>
          <Badge tone={w.state === "active" ? "ok" : "muted"}>{w.state}</Badge>
          <Button size="sm" icon={Play} title="Requires a workflow_dispatch trigger in the workflow file"
            onClick={async () => {
              const ref = status?.branch ?? "main";
              if (await confirmDialog({ title: `Run “${w.name}”?`, body: `Dispatches the workflow on ${ref}. It must declare an on: workflow_dispatch trigger.`, confirm: "Run workflow" })) run("Dispatching workflow", () => api.ghDispatch(owner, name, w.id, ref), { success: "Workflow dispatched" });
            }}>Run</Button>
          <IconButton icon={ExternalLink} label="Open on GitHub" onClick={() => openUrl(w.html_url)} />
        </div>
      ))}
    </div>
  );
}

function Releases({ owner, name }: { owner: string; name: string }) {
  const { run } = useApp();
  const [rels, setRels] = useState<GhRelease[] | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [wizard, setWizard] = useState(false);
  const [sel, setSel] = useState<GhRelease | null>(null);
  const load = () => { setErr(null); api.ghReleases(owner, name).then((r) => { setRels(r); setSel((s) => (s ? r.find((x) => x.id === s.id) ?? null : null)); }).catch((e) => { setErr(errText(e)); setRels([]); }); };
  useEffect(load, [owner, name]);
  return (
    <div className="flex h-full">
      <div className="flex w-80 flex-col border-r border-line">
        <div className="flex items-center gap-2 border-b border-line px-3 py-1.5"><Button size="sm" variant="primary" icon={Rocket} onClick={() => setWizard(true)}>New release</Button><div className="flex-1" /><IconButton icon={RefreshCw} label="Refresh" onClick={load} /></div>
        {err && <ErrorBox error={err} onRetry={load} />}
        <div className="min-h-0 flex-1 overflow-auto">
          {rels === null ? <Skeleton /> : rels.length === 0 ? <Empty icon={Tag} title="No releases yet" /> : rels.map((r) => (
            <button key={r.id} onClick={() => setSel(r)} className={cls("block w-full border-b border-line/50 px-3 py-2 text-left text-[13px]", sel?.id === r.id ? "bg-accent/15" : "hover:bg-surface2")}>
              <div className="flex items-center gap-1.5 font-medium">{r.name || r.tag_name}{r.draft && <Badge>draft</Badge>}{r.prerelease && <Badge tone="warn">pre</Badge>}</div>
              <div className="text-xs text-muted">{r.tag_name} · {agoIso(r.published_at ?? r.created_at)} · {r.assets.length} asset(s)</div>
            </button>
          ))}
        </div>
      </div>
      <div className="min-w-0 flex-1 overflow-auto">
        {sel ? (
          <div className="space-y-3 p-4">
            <div className="flex items-center justify-between"><div className="text-lg font-semibold">{sel.name || sel.tag_name}</div>
              <div className="flex gap-1">
                <Button size="sm" icon={FileUp} onClick={async () => {
                  const f = await openDialog({ multiple: false, title: "Choose a file to attach" });
                  if (typeof f === "string") { await run("Uploading asset", () => api.ghUploadAsset(owner, name, sel.id, f), { success: "Asset uploaded" }); load(); }
                }}>Upload asset</Button>
                <Button size="sm" icon={ExternalLink} onClick={() => openUrl(sel.html_url)}>{sel.draft ? "Edit / publish on GitHub" : "GitHub"}</Button>
              </div>
            </div>
            {sel.body ? <Markdown source={sel.body} /> : <div className="text-xs text-muted">No release notes.</div>}
            {sel.assets.length > 0 && (
              <Panel title="Assets">{sel.assets.map((a) => <div key={a.id} className="flex items-center gap-2 border-t border-line/50 px-3 py-1.5 text-[12px] first:border-0"><span className="flex-1 truncate">{a.name}</span><span className="text-muted">{bytes(a.size)} · {a.download_count} downloads</span></div>)}</Panel>
            )}
          </div>
        ) : <Empty icon={Tag} title="Select a release" />}
      </div>
      <ReleaseWizard open={wizard} onClose={() => setWizard(false)} owner={owner} name={name} onCreated={(r) => { load(); setSel(r); }} />
    </div>
  );
}

function ReleaseWizard({ open, onClose, owner, name, onCreated }: { open: boolean; onClose: () => void; owner: string; name: string; onCreated: (r: GhRelease) => void }) {
  const { root, status, run } = useApp();
  const [draft, setDraft] = useState<ChangelogDraft | null>(null);
  const [tag, setTag] = useState("");
  const [title, setTitle] = useState("");
  const [notes, setNotes] = useState("");
  const [isDraft, setIsDraft] = useState(true);
  const [pre, setPre] = useState(false);
  const [generate, setGenerate] = useState(false);
  const [target, setTarget] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!open || !root) return;
    setError(null);
    api.changelog(root).then((d) => { setDraft(d); setTag(`v${d.suggestedVersion}`); setTitle(`v${d.suggestedVersion}`); setNotes(d.markdown); }).catch((e) => setError(errText(e)));
    setTarget(status?.branch ?? "main");
  }, [open]);
  const unpushed = (status?.ahead ?? 0) > 0;
  const create = async () => {
    setBusy(true);
    const r = await run("Creating release", () => api.ghCreateRelease(root!, owner, name, { tag_name: tag.trim(), target_commitish: target || null, name: title.trim() || tag.trim(), body: notes, draft: isDraft, prerelease: pre, generate_release_notes: generate }), { success: isDraft ? "Draft release created" : "Release published" });
    setBusy(false);
    if (r) { onCreated(r); onClose(); }
  };
  return (
    <Modal open={open} onClose={onClose} title="New release" width={720} footer={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" icon={Rocket} loading={busy} disabled={!/^[\w.\-/]+$/.test(tag.trim())} onClick={create}>{isDraft ? "Create draft" : "Publish release"}</Button></>}>
      {error && <ErrorBox error={error} />}
      {!draft && !error ? <Skeleton /> : (
        <div className="space-y-3">
          {unpushed && <div className="flex items-center gap-1.5 rounded border border-warn/40 bg-warn/10 p-2 text-[12px] text-warn"><CircleAlert size={13} />You have {status?.ahead} unpushed commit(s). Push first so the release includes them.</div>}
          <div className="grid gap-3 sm:grid-cols-3">
            <Field label="Tag" hint={draft?.from ? `Previous: ${draft.from}` : "First release"}><Input value={tag} onChange={(e) => setTag(e.target.value)} /></Field>
            <Field label="Title"><Input value={title} onChange={(e) => setTitle(e.target.value)} /></Field>
            <Field label="Target branch"><Input value={target} onChange={(e) => setTarget(e.target.value)} /></Field>
          </div>
          <Field label={`Release notes (${draft?.commitCount ?? 0} commits since ${draft?.from ?? "the beginning"})`}><TextArea rows={12} className="font-mono text-[12px]" value={notes} onChange={(e) => setNotes(e.target.value)} /></Field>
          <div className="flex flex-wrap gap-4">
            <Checkbox checked={isDraft} onChange={setIsDraft} label="Save as draft (recommended)" />
            <Checkbox checked={pre} onChange={setPre} label="Pre-release" />
            <Checkbox checked={generate} onChange={setGenerate} label="Append GitHub-generated notes" />
          </div>
          <div className="text-[11px] text-muted">If the tag doesn't exist, GitHub creates it on the target branch. Binaries built by your release workflow can be attached afterwards.</div>
        </div>
      )}
    </Modal>
  );
}

export { Select };
