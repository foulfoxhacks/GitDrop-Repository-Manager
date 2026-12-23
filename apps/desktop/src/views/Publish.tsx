// SPDX-License-Identifier: Apache-2.0
// One-click GitHub publish wizard: inspect → configure → review → publish.
import { useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { CheckCircle2, CircleAlert, ExternalLink, Loader2, Lock, RefreshCw, ShieldAlert, TriangleAlert, UploadCloud, Globe } from "lucide-react";
import { api, errText } from "../api";
import { useApp } from "../store";
import { Badge, Button, Checkbox, Empty, ErrorBox, Field, Header, Input, Panel, Skeleton, TextArea, confirmDialog } from "../components/ui";
import { bytes, cls } from "../lib/format";
import type { PublishPlan, PublishResult } from "../types";

const NAME_RE = /^[A-Za-z0-9._-]{1,100}$/;

export default function Publish() {
  const { active, accounts, setView, bump, openWorkspace, refreshStatus } = useApp();
  const [plan, setPlan] = useState<PublishPlan | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [priv, setPriv] = useState(true);
  const [branch, setBranch] = useState("main");
  const [message, setMessage] = useState("Initial commit");
  const [gitignore, setGitignore] = useState<string | null>(null);
  const [useGitignore, setUseGitignore] = useState(true);
  const [excl, setExcl] = useState<string[]>([]);
  const [lfs, setLfs] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [log, setLog] = useState<{ step: string; message: string }[]>([]);
  const [result, setResult] = useState<PublishResult | null>(null);
  const [owner, setOwner] = useState("");

  const load = async () => {
    if (!active) return;
    setError(null); setPlan(null); setResult(null); setLog([]);
    try {
      const p = await api.publishPlan(active.root);
      setPlan(p);
      setName(p.suggestedName);
      setBranch(p.currentBranch ?? "main");
      setGitignore(p.gitignoreSuggestion);
      setUseGitignore(!!p.gitignoreSuggestion);
      setExcl(p.suggestedExclusions);
      setLfs(p.lfs.patterns);
      setMessage(p.hasCommits ? "Prepare for publishing" : "Initial commit");
    } catch (e) {
      setError(errText(e));
    }
  };
  useEffect(() => { load(); }, [active?.root]);
  useEffect(() => { if (accounts?.active) setOwner(accounts.active); }, [accounts?.active]);

  useEffect(() => {
    const un = listen<{ step: string; message: string }>("publish://progress", (e) => setLog((l) => [...l, e.payload]));
    return () => { un.then((f) => f()); };
  }, []);

  const blockers = useMemo(() => {
    const b: string[] = [];
    if (!accounts?.active) b.push("Connect a GitHub account in Settings.");
    if (!NAME_RE.test(name) || name === "." || name === "..") b.push("Repository name may only contain letters, numbers, '.', '-' and '_'.");
    if (plan && !plan.identityOk) b.push("Set your Git name and email (Changes → Set identity, or Settings).");
    if (plan && plan.lfs.blockedFiles.some((f) => !lfs.some((p) => globMatch(p, f.path)))) b.push("Some files exceed GitHub's 100 MB limit — track them with Git LFS or exclude them.");
    if (plan && plan.lfs.blockedFiles.length && !plan.lfsInstalled && lfs.length) b.push("Git LFS is not installed. Install it from git-lfs.com or exclude the large files.");
    if (!/^[A-Za-z0-9._/-]+$/.test(branch)) b.push("Invalid branch name.");
    return b;
  }, [accounts, name, plan, lfs, branch]);

  if (!active) return null;
  if (error) return <div className="h-full"><Header title="Publish to GitHub" /><ErrorBox error={error} onRetry={load} /></div>;
  if (!plan) return <div className="h-full"><Header title="Publish to GitHub" subtitle="Inspecting project…" /><Skeleton rows={10} /></div>;

  const publish = async () => {
    const findings = plan.findings.filter((f) => !excl.some((e) => f.path === e || f.path.startsWith(e.replace(/\/$/, "") + "/")));
    let allowSecrets = false;
    if (findings.length) {
      allowSecrets = await confirmDialog({
        title: "Possible secrets will be published",
        body: <div><ul className="max-h-40 overflow-auto font-mono text-xs">{findings.map((f, i) => <li key={i}>{f.path}:{f.line} — {f.description}</li>)}</ul><p className="mt-2 text-xs">Exclude these files instead. Anything pushed to GitHub — even privately — should be considered exposed.</p></div>,
        confirm: "Publish anyway", danger: true, requireText: "publish secrets",
      });
      if (!allowSecrets) return;
    }
    if (!priv && !(await confirmDialog({ title: "Make this repository public?", body: `Anyone on the internet will be able to see ${plan.fileCount} files in ${owner}/${name}.`, confirm: "Publish publicly" }))) return;
    setBusy(true); setLog([]); setResult(null);
    try {
      const r = await api.publishExecute({
        path: active.root, owner, name, description: description.trim() || null, private: priv, branch,
        gitignore: useGitignore ? gitignore : null, exclude: excl, lfsPatterns: lfs, commitMessage: message.trim() || "Initial commit", allowSecrets,
        org: owner !== accounts?.active ? owner : null,
      });
      setResult(r);
      await openWorkspace(active.root);
      refreshStatus(); bump();
    } catch (e) {
      setLog((l) => [...l, { step: "error", message: errText(e) }]);
    } finally {
      setBusy(false);
    }
  };

  if (result) {
    return (
      <div className="h-full overflow-auto">
        <Header title="Published" />
        <div className="mx-auto max-w-xl space-y-4 p-8 text-center">
          <CheckCircle2 size={44} className="mx-auto text-ok" />
          <div className="text-lg font-semibold">{owner}/{name} is on GitHub</div>
          <div className="text-[13px] text-muted">{result.repoExisted ? "Pushed to the existing repository." : "Created a new repository and pushed."} Branch <b>{result.branch}</b> · commit <span className="font-mono">{result.commit.slice(0, 7)}</span> · {result.verified ? "remote verified" : "verification pending"}</div>
          <div className="flex justify-center gap-2">
            <Button variant="primary" icon={ExternalLink} onClick={() => openUrl(result.htmlUrl)}>Open on GitHub</Button>
            <Button onClick={() => setView("cicd")}>Set up CI/CD</Button>
            <Button onClick={() => setView("changes")}>Back to changes</Button>
          </div>
          <Panel title="Log" className="text-left"><pre className="selectable max-h-60 overflow-auto p-3 font-mono text-[11px] text-muted">{result.log.join("\n")}</pre></Panel>
        </div>
      </div>
    );
  }

  return (
    <div className="flex h-full flex-col">
      <Header title="Publish to GitHub" subtitle={plan.githubRemote ? `Already linked to ${plan.githubRemote} — publishing will push your work there.` : "Create a GitHub repository from this folder in one step."}
        actions={<Button size="sm" icon={RefreshCw} onClick={load} disabled={busy}>Re-scan</Button>} />
      <div className="min-h-0 flex-1 overflow-auto">
        <div className="mx-auto grid max-w-5xl gap-4 p-4 lg:grid-cols-[1fr_340px]">
          <div className="space-y-4">
            <Panel title="Repository">
              <div className="grid gap-3 p-3 sm:grid-cols-2">
                <Field label="Owner">
                  <Input value={owner} onChange={(e) => setOwner(e.target.value)} placeholder="your-login or an organization" />
                </Field>
                <Field label="Name" hint={!NAME_RE.test(name) ? <span className="text-err">Letters, numbers, '.', '-' and '_' only</span> : undefined}>
                  <Input value={name} onChange={(e) => setName(e.target.value)} />
                </Field>
                <div className="sm:col-span-2"><Field label="Description (optional)"><Input value={description} onChange={(e) => setDescription(e.target.value)} maxLength={350} /></Field></div>
                <div className="flex gap-2 sm:col-span-2">
                  {[{ v: true, icon: Lock, t: "Private", d: "Only you and people you invite" }, { v: false, icon: Globe, t: "Public", d: "Anyone can see this repository" }].map((o) => (
                    <button key={o.t} onClick={() => setPriv(o.v)} className={cls("flex flex-1 items-start gap-2 rounded-lg border p-3 text-left", priv === o.v ? "border-accent bg-accent/10" : "border-line hover:border-accent/50")}>
                      <o.icon size={16} className="mt-0.5" />
                      <div><div className="text-[13px] font-medium">{o.t}</div><div className="text-xs text-muted">{o.d}</div></div>
                    </button>
                  ))}
                </div>
                <Field label="Branch"><Input value={branch} onChange={(e) => setBranch(e.target.value)} /></Field>
                <Field label="Commit message" hint={plan.uncommitted ? `${plan.uncommitted} uncommitted change(s) will be committed` : plan.hasCommits ? "No changes to commit — existing history is pushed" : undefined}>
                  <Input value={message} onChange={(e) => setMessage(e.target.value)} />
                </Field>
              </div>
            </Panel>

            {plan.findings.length > 0 && (
              <Panel title={<span className="flex items-center gap-1.5 text-err"><ShieldAlert size={14} /> Possible secrets ({plan.findings.length})</span>}>
                <div className="space-y-1 p-3">
                  {plan.findings.map((f, i) => {
                    const ex = excl.includes(f.path);
                    return (
                      <div key={i} className="flex items-center gap-2 text-[12px]">
                        <Checkbox checked={ex} onChange={(v) => setExcl((x) => (v ? [...x, f.path] : x.filter((y) => y !== f.path)))} label={<span><span className="font-mono">{f.path}:{f.line}</span> <span className="text-muted">— {f.description}</span></span>} />
                      </div>
                    );
                  })}
                  <div className="pt-1 text-[11px] text-muted">Checked files are excluded from the repository and added to .gitignore.</div>
                </div>
              </Panel>
            )}

            <Panel title={`Files (${plan.fileCount} · ${bytes(plan.totalBytes)})`}>
              <div className="space-y-3 p-3">
                {plan.suggestedExclusions.length > 0 && (
                  <div>
                    <div className="mb-1 text-xs font-medium text-muted">Suggested exclusions (secrets, build output, caches)</div>
                    <div className="flex flex-wrap gap-x-4 gap-y-1">
                      {plan.suggestedExclusions.map((p) => <Checkbox key={p} checked={excl.includes(p)} onChange={(v) => setExcl((x) => (v ? [...x, p] : x.filter((y) => y !== p)))} label={<span className="font-mono text-xs">{p}</span>} />)}
                    </div>
                  </div>
                )}
                {gitignore && (
                  <div>
                    <Checkbox checked={useGitignore} onChange={setUseGitignore} label={`Add a .gitignore for ${plan.project.labels.filter((l) => l !== "Git repository").join(", ") || "this project"}`} />
                    {useGitignore && <TextArea className="mt-2 font-mono text-[11px]" rows={6} value={gitignore} onChange={(e) => setGitignore(e.target.value)} />}
                  </div>
                )}
                <details>
                  <summary className="cursor-pointer text-xs text-muted">Show files to publish</summary>
                  <div className="mt-1 max-h-56 overflow-auto rounded border border-line bg-bg p-2 font-mono text-[11px] text-muted">
                    {plan.files.map((f) => <div key={f} className={excl.some((e) => f === e || f.startsWith(e.replace(/\/$/, "") + "/")) ? "line-through opacity-50" : ""}>{f}</div>)}
                    {plan.fileCount > plan.files.length && <div>… and {plan.fileCount - plan.files.length} more</div>}
                  </div>
                </details>
              </div>
            </Panel>

            {(plan.lfs.largeFiles.length > 0 || plan.lfs.patterns.length > 0) && (
              <Panel title="Large files & Git LFS">
                <div className="space-y-2 p-3 text-[12px]">
                  {!plan.lfsInstalled && <div className="flex items-center gap-1.5 text-warn"><TriangleAlert size={13} /> Git LFS is not installed.</div>}
                  {plan.lfs.blockedFiles.map((f) => <div key={f.path} className="text-err">{f.path} — {bytes(f.size)} (over GitHub's 100 MB limit)</div>)}
                  {plan.lfs.largeFiles.filter((f) => !plan.lfs.blockedFiles.some((b) => b.path === f.path)).map((f) => <div key={f.path} className="text-warn">{f.path} — {bytes(f.size)}</div>)}
                  <div className="flex flex-wrap gap-x-4 gap-y-1 pt-1">
                    {plan.lfs.patterns.map((p) => <Checkbox key={p} checked={lfs.includes(p)} onChange={(v) => setLfs((x) => (v ? [...x, p] : x.filter((y) => y !== p)))} label={<span className="font-mono">Track {p}</span>} />)}
                  </div>
                </div>
              </Panel>
            )}
          </div>

          <div className="space-y-4">
            <Panel title="Review">
              <div className="space-y-2 p-3 text-[12px]">
                <Row ok label={`Project: ${plan.project.labels.join(", ") || "folder"}`} />
                <Row ok={plan.isRepo} warn={!plan.isRepo} label={plan.isRepo ? `Git repository on ${plan.currentBranch ?? "?"}` : "Will initialize a Git repository"} />
                <Row ok={plan.identityOk} label={plan.identityOk ? "Git identity configured" : "Git identity missing"} />
                <Row ok={!!accounts?.active} label={accounts?.active ? `Signed in as ${accounts.active}` : "Not signed in to GitHub"} />
                <Row ok={plan.findings.length === 0} warn={plan.findings.length > 0} label={plan.findings.length ? `${plan.findings.length} possible secret(s)` : "No secrets detected"} />
                <Row ok={plan.lfs.blockedFiles.length === 0} warn={plan.lfs.blockedFiles.length > 0} label={plan.lfs.blockedFiles.length ? `${plan.lfs.blockedFiles.length} file(s) over 100 MB` : "No oversized files"} />
                {plan.githubRemote && <Row ok label={`Remote: ${plan.githubRemote}`} />}
              </div>
              {blockers.length > 0 && <div className="space-y-1 border-t border-line p-3 text-[12px] text-err">{blockers.map((b) => <div key={b} className="flex gap-1.5"><CircleAlert size={13} className="mt-0.5 shrink-0" />{b}</div>)}</div>}
              <div className="border-t border-line p-3">
                {!accounts?.active ? (
                  <Button className="w-full" variant="primary" onClick={() => setView("settings")}>Connect GitHub</Button>
                ) : (
                  <Button className="w-full" variant="primary" icon={UploadCloud} loading={busy} disabled={blockers.length > 0} onClick={publish}>
                    Publish {priv ? "privately" : "publicly"}
                  </Button>
                )}
                <div className="mt-2 text-center text-[11px] text-muted">GitDrop never force-pushes or overwrites remote history.</div>
              </div>
            </Panel>
            {log.length > 0 && (
              <Panel title="Progress">
                <div className="space-y-1 p-3 text-[12px]">
                  {log.map((l, i) => (
                    <div key={i} className={cls("flex gap-1.5", l.step === "error" && "text-err")}>
                      {l.step === "error" ? <CircleAlert size={13} className="mt-0.5 shrink-0" /> : i === log.length - 1 && busy ? <Loader2 size={13} className="mt-0.5 shrink-0 animate-spin text-accent" /> : <CheckCircle2 size={13} className="mt-0.5 shrink-0 text-ok" />}
                      <span className="selectable whitespace-pre-wrap">{l.message}</span>
                    </div>
                  ))}
                </div>
              </Panel>
            )}
          </div>
        </div>
        {plan.fileCount === 0 && !plan.hasCommits && <Empty icon={UploadCloud} title="This folder is empty">Add some files before publishing.</Empty>}
      </div>
    </div>
  );
}

function Row({ ok, warn, label }: { ok?: boolean; warn?: boolean; label: string }) {
  return (
    <div className="flex items-start gap-1.5">
      {ok ? <CheckCircle2 size={13} className="mt-0.5 shrink-0 text-ok" /> : warn ? <TriangleAlert size={13} className="mt-0.5 shrink-0 text-warn" /> : <CircleAlert size={13} className="mt-0.5 shrink-0 text-err" />}
      <span>{label}</span>
    </div>
  );
}

function globMatch(pattern: string, path: string) {
  const re = new RegExp("^" + pattern.replace(/[.+^${}()|[\]\\]/g, "\\$&").replace(/\*\*/g, "\u00a7").replace(/\*/g, "[^/]*").replace(/\u00a7/g, ".*").replace(/\?/g, ".") + "$", "i");
  return re.test(path) || re.test(path.split("/").pop() ?? "");
}

export { Badge };
