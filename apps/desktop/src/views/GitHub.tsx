// SPDX-License-Identifier: Apache-2.0
// GitHub repository dashboard: overview, pull requests, issues, remote code browser.
import { useEffect, useMemo, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { CircleDot, Download, ExternalLink, File, Folder, GitFork, GitPullRequest, Lock, RefreshCw, Search, ShieldCheck, Star, ChevronRight } from "lucide-react";
import { api, errText } from "../api";
import { useApp } from "../store";
import { Badge, Button, Empty, ErrorBox, Header, Input, Panel, Select, Skeleton, Tabs } from "../components/ui";
import { Markdown } from "../components/widgets";
import { CloneDialog } from "./Welcome";
import { agoIso, bytes, cls } from "../lib/format";
import type { GhContent, GhIssue, GhPull, GhRepo, GhReview, Slug } from "../types";

export function useSlug(): { slug: Slug | null; loading: boolean } {
  const { root, active, revision } = useApp();
  const [slug, setSlug] = useState<Slug | null>(null);
  const [loading, setLoading] = useState(true);
  useEffect(() => {
    setLoading(true);
    if (!root || !active?.isRepo) { setSlug(null); setLoading(false); return; }
    api.ghSlug(root).then(setSlug).catch(() => setSlug(null)).finally(() => setLoading(false));
  }, [root, revision]);
  return { slug, loading };
}

export default function GitHub() {
  const { accounts, setView } = useApp();
  const { slug, loading } = useSlug();
  const [picked, setPicked] = useState<{ owner: string; name: string } | null>(null);
  const [picking, setPicking] = useState(false);
  const target = picked ?? (slug ? { owner: slug.owner, name: slug.name } : null);

  if (!accounts?.active) {
    return <div className="h-full"><Header title="GitHub" /><Empty icon={GitPullRequest} title="Connect GitHub" action={<Button variant="primary" onClick={() => setView("settings")}>Connect account</Button>}>Sign in to browse your repositories, pull requests, issues and code.</Empty></div>;
  }
  if (loading) return <Skeleton rows={8} />;
  if (picking || !target) return <RepoPicker onPick={(o, n) => { setPicked({ owner: o, name: n }); setPicking(false); }} />;
  return <RepoDashboard key={`${target.owner}/${target.name}`} owner={target.owner} name={target.name} onBack={picked && slug ? () => setPicked(null) : undefined} onPick={() => setPicking(true)} />;
}

function RepoPicker({ onPick }: { onPick: (owner: string, name: string) => void }) {
  const [repos, setRepos] = useState<GhRepo[] | null>(null);
  const [q, setQ] = useState("");
  const [err, setErr] = useState<string | null>(null);
  const [clone, setClone] = useState<string | null>(null);
  const load = () => { setErr(null); api.ghRepos().then(setRepos).catch((e) => { setErr(errText(e)); setRepos([]); }); };
  useEffect(load, []);
  const list = useMemo(() => (repos ?? []).filter((r) => r.full_name.toLowerCase().includes(q.toLowerCase())), [repos, q]);
  return (
    <div className="flex h-full flex-col">
      <Header title="Your repositories" subtitle={repos ? `${repos.length} repositories` : undefined} actions={<>
        <div className="relative w-64"><Search size={13} className="absolute left-2 top-2.5 text-muted" /><Input className="h-7 pl-7" placeholder="Filter" value={q} onChange={(e) => setQ(e.target.value)} /></div>
        <Button size="sm" icon={RefreshCw} onClick={load}>Refresh</Button>
      </>} />
      {err && <ErrorBox error={err} onRetry={load} />}
      <div className="min-h-0 flex-1 overflow-auto">
        {repos === null ? <Skeleton rows={12} /> : list.length === 0 ? <Empty icon={GitPullRequest} title="No repositories">Nothing matches.</Empty> : list.map((r) => (
          <div key={r.id} className="group flex items-center gap-3 border-b border-line/50 px-4 py-2.5 text-[13px] hover:bg-surface2">
            <button className="min-w-0 flex-1 text-left" onClick={() => onPick(r.owner.login, r.name)}>
              <div className="flex items-center gap-2"><span className="font-medium">{r.full_name}</span>{r.private && <Badge><Lock size={10} />private</Badge>}{r.fork && <Badge>fork</Badge>}{r.archived && <Badge tone="warn">archived</Badge>}</div>
              {r.description && <div className="truncate text-xs text-muted">{r.description}</div>}
              <div className="mt-0.5 flex gap-3 text-[11px] text-muted">{r.language && <span>{r.language}</span>}<span className="flex items-center gap-0.5"><Star size={10} />{r.stargazers_count}</span><span>updated {agoIso(r.pushed_at)}</span></div>
            </button>
            <Button size="sm" icon={Download} className="opacity-0 group-hover:opacity-100" onClick={() => setClone(r.clone_url)}>Clone</Button>
          </div>
        ))}
      </div>
      <CloneDialog open={!!clone} onClose={() => setClone(null)} initialUrl={clone ?? ""} />
    </div>
  );
}

function RepoDashboard({ owner, name, onBack, onPick }: { owner: string; name: string; onBack?: () => void; onPick: () => void }) {
  const [repo, setRepo] = useState<GhRepo | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [tab, setTab] = useState<"overview" | "pulls" | "issues" | "code">("overview");
  const load = () => { setErr(null); api.ghRepo(owner, name).then(setRepo).catch((e) => setErr(errText(e))); };
  useEffect(load, [owner, name]);
  return (
    <div className="flex h-full flex-col">
      <Header
        title={<span className="flex items-center gap-2">{owner}/{name} {repo?.private && <Badge><Lock size={10} />private</Badge>}</span>}
        subtitle={repo?.description ?? undefined}
        actions={<>
          {onBack && <Button size="sm" onClick={onBack}>This workspace</Button>}
          <Button size="sm" onClick={onPick}>Other repositories</Button>
          {repo && <Button size="sm" icon={ExternalLink} onClick={() => openUrl(repo.html_url)}>Open on GitHub</Button>}
        </>}
      />
      <Tabs tabs={[{ id: "overview" as const, label: "Overview" }, { id: "pulls" as const, label: "Pull requests" }, { id: "issues" as const, label: "Issues" }, { id: "code" as const, label: "Code" }]} value={tab} onChange={setTab} />
      {err && <ErrorBox error={err} onRetry={load} />}
      <div className="min-h-0 flex-1 overflow-auto">
        {!repo && !err ? <Skeleton /> : repo && (
          tab === "overview" ? <Overview repo={repo} /> : tab === "pulls" ? <Pulls owner={owner} name={name} /> : tab === "issues" ? <Issues owner={owner} name={name} /> : <CodeBrowser owner={owner} name={name} branch={repo.default_branch ?? "main"} />
        )}
      </div>
    </div>
  );
}

function Overview({ repo }: { repo: GhRepo }) {
  const [protection, setProtection] = useState<any | null | undefined>(undefined);
  const [readme, setReadme] = useState<string | null>(null);
  const [rate, setRate] = useState<{ remaining: number | null; limit: number | null } | null>(null);
  useEffect(() => {
    const b = repo.default_branch ?? "main";
    if (repo.permissions?.admin) api.ghProtection(repo.owner.login, repo.name, b).then(setProtection).catch(() => setProtection(null));
    else setProtection(undefined);
    api.ghContents(repo.owner.login, repo.name, "README.md").then((c) => {
      const f = c[0];
      if (f?.content && f.encoding === "base64") setReadme(decodeB64(f.content));
    }).catch(() => setReadme(null));
    api.ghRate().then(setRate).catch(() => {});
  }, [repo.id]);
  const stats = [
    { icon: Star, label: "Stars", v: repo.stargazers_count },
    { icon: GitFork, label: "Forks", v: repo.forks_count },
    { icon: CircleDot, label: "Open issues + PRs", v: repo.open_issues_count },
  ];
  return (
    <div className="grid gap-4 p-4 lg:grid-cols-[1fr_300px]">
      <Panel title="README">
        <div className="p-4">{readme ? <Markdown source={readme} /> : <div className="text-xs text-muted">No README.md in the repository root.</div>}</div>
      </Panel>
      <div className="space-y-4">
        <Panel title="About">
          <div className="space-y-2 p-3 text-[12px]">
            {stats.map((s) => <div key={s.label} className="flex items-center gap-2"><s.icon size={13} className="text-muted" /><span className="flex-1">{s.label}</span><b>{s.v}</b></div>)}
            <div className="flex justify-between"><span className="text-muted">Default branch</span><span>{repo.default_branch}</span></div>
            <div className="flex justify-between"><span className="text-muted">License</span><span>{repo.license?.spdx_id ?? "none"}</span></div>
            <div className="flex justify-between"><span className="text-muted">Language</span><span>{repo.language ?? "—"}</span></div>
            <div className="flex justify-between"><span className="text-muted">Last push</span><span>{agoIso(repo.pushed_at)}</span></div>
            {repo.topics.length > 0 && <div className="flex flex-wrap gap-1 pt-1">{repo.topics.map((t) => <Badge key={t} tone="accent">{t}</Badge>)}</div>}
          </div>
        </Panel>
        <Panel title={<span className="flex items-center gap-1.5"><ShieldCheck size={13} /> Branch protection</span>}>
          <div className="p-3 text-[12px]">
            {protection === undefined ? <span className="text-muted">{repo.permissions?.admin ? "Loading…" : "Admin access is required to view protection rules."}</span>
              : protection === null ? <span className="text-warn">{repo.default_branch} is not protected. Consider requiring pull requests and status checks.</span>
              : (
                <ul className="space-y-1">
                  <li>Required reviews: {protection.required_pull_request_reviews ? protection.required_pull_request_reviews.required_approving_review_count ?? 1 : "no"}</li>
                  <li>Status checks: {protection.required_status_checks?.contexts?.length ? protection.required_status_checks.contexts.join(", ") : "none"}</li>
                  <li>Force pushes: {protection.allow_force_pushes?.enabled ? "allowed" : "blocked"}</li>
                  <li>Deletions: {protection.allow_deletions?.enabled ? "allowed" : "blocked"}</li>
                </ul>
              )}
          </div>
        </Panel>
        {rate && <div className="text-center text-[11px] text-muted">API rate limit: {rate.remaining ?? "?"} / {rate.limit ?? "?"} remaining</div>}
      </div>
    </div>
  );
}

function Pulls({ owner, name }: { owner: string; name: string }) {
  const [state, setState] = useState("open");
  const [pulls, setPulls] = useState<GhPull[] | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [reviews, setReviews] = useState<Record<number, GhReview[]>>({});
  const load = () => { setPulls(null); setErr(null); api.ghPulls(owner, name, state).then(setPulls).catch((e) => { setErr(errText(e)); setPulls([]); }); };
  useEffect(load, [state]);
  return (
    <div>
      <div className="flex items-center gap-2 border-b border-line px-4 py-2">
        <Select value={state} onChange={(e) => setState(e.target.value)} className="h-7 text-xs"><option value="open">Open</option><option value="closed">Closed</option><option value="all">All</option></Select>
        <Button size="sm" icon={RefreshCw} onClick={load}>Refresh</Button>
      </div>
      {err && <ErrorBox error={err} onRetry={load} />}
      {pulls === null ? <Skeleton /> : pulls.length === 0 ? <Empty icon={GitPullRequest} title={`No ${state === "all" ? "" : state} pull requests`} /> : pulls.map((p) => (
        <div key={p.number} className="border-b border-line/50 px-4 py-2.5 text-[13px]">
          <div className="flex items-start gap-2">
            <GitPullRequest size={15} className={cls("mt-0.5 shrink-0", p.merged_at ? "text-accent" : p.state === "open" ? "text-ok" : "text-err")} />
            <div className="min-w-0 flex-1">
              <button className="text-left font-medium hover:underline" onClick={() => openUrl(p.html_url)}>{p.title}</button>
              {p.draft && <Badge className="ml-2">draft</Badge>}
              {p.labels.map((l) => <Badge key={l.name} className="ml-1">{l.name}</Badge>)}
              <div className="text-xs text-muted">#{p.number} · {p.head.ref} → {p.base.ref} · {p.user?.login} · updated {agoIso(p.updated_at)}{p.merged_at && " · merged"}</div>
              {reviews[p.number] && <div className="mt-1 flex flex-wrap gap-1">{reviews[p.number].length === 0 ? <span className="text-xs text-muted">No reviews yet</span> : reviews[p.number].map((r) => <Badge key={r.id} tone={r.state === "APPROVED" ? "ok" : r.state === "CHANGES_REQUESTED" ? "err" : "muted"}>{r.user?.login}: {r.state.toLowerCase().replace("_", " ")}</Badge>)}</div>}
            </div>
            <Button size="sm" variant="ghost" onClick={() => api.ghReviews(owner, name, p.number).then((r) => setReviews((x) => ({ ...x, [p.number]: r })))}>Reviews</Button>
          </div>
        </div>
      ))}
    </div>
  );
}

function Issues({ owner, name }: { owner: string; name: string }) {
  const [state, setState] = useState("open");
  const [issues, setIssues] = useState<GhIssue[] | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const load = () => { setIssues(null); setErr(null); api.ghIssues(owner, name, state).then(setIssues).catch((e) => { setErr(errText(e)); setIssues([]); }); };
  useEffect(load, [state]);
  return (
    <div>
      <div className="flex items-center gap-2 border-b border-line px-4 py-2">
        <Select value={state} onChange={(e) => setState(e.target.value)} className="h-7 text-xs"><option value="open">Open</option><option value="closed">Closed</option><option value="all">All</option></Select>
        <Button size="sm" icon={RefreshCw} onClick={load}>Refresh</Button>
        <Button size="sm" icon={ExternalLink} onClick={() => openUrl(`https://github.com/${owner}/${name}/issues/new`)}>New issue on GitHub</Button>
      </div>
      {err && <ErrorBox error={err} onRetry={load} />}
      {issues === null ? <Skeleton /> : issues.length === 0 ? <Empty icon={CircleDot} title={`No ${state === "all" ? "" : state} issues`} /> : issues.map((i) => (
        <div key={i.number} className="flex items-start gap-2 border-b border-line/50 px-4 py-2.5 text-[13px]">
          <CircleDot size={15} className={cls("mt-0.5 shrink-0", i.state === "open" ? "text-ok" : "text-accent")} />
          <div className="min-w-0 flex-1">
            <button className="text-left font-medium hover:underline" onClick={() => openUrl(i.html_url)}>{i.title}</button>
            {i.labels.map((l) => <span key={l.name} className="ml-1 inline-block rounded px-1.5 text-[11px]" style={{ background: l.color ? `#${l.color}33` : undefined, color: l.color ? `#${l.color}` : undefined }}>{l.name}</span>)}
            <div className="text-xs text-muted">#{i.number} · {i.user?.login} · {i.comments} comments · updated {agoIso(i.updated_at)}</div>
          </div>
        </div>
      ))}
    </div>
  );
}

function CodeBrowser({ owner, name, branch }: { owner: string; name: string; branch: string }) {
  const [path, setPath] = useState("");
  const [items, setItems] = useState<GhContent[] | null>(null);
  const [file, setFile] = useState<{ path: string; text: string | null; url: string | null; size: number } | null>(null);
  const [err, setErr] = useState<string | null>(null);
  useEffect(() => {
    setItems(null); setErr(null);
    api.ghContents(owner, name, path, branch).then((c) => {
      if (c.length === 1 && c[0].type === "file" && c[0].path === path) {
        const f = c[0];
        setFile({ path: f.path, text: f.content && f.encoding === "base64" ? decodeB64(f.content) : null, url: f.html_url, size: f.size });
        setPath(path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "");
      } else {
        setItems([...c].sort((a, b) => (a.type === b.type ? a.name.localeCompare(b.name) : a.type === "dir" ? -1 : 1)));
      }
    }).catch((e) => { setErr(errText(e)); setItems([]); });
  }, [path, owner, name, branch]);
  const crumbs = path ? path.split("/") : [];
  return (
    <div className="flex h-full">
      <div className="flex w-80 shrink-0 flex-col border-r border-line">
        <div className="flex flex-wrap items-center gap-0.5 border-b border-line px-3 py-1.5 text-[12px]">
          <button className="hover:underline" onClick={() => setPath("")}>{name}</button>
          {crumbs.map((c, i) => <span key={i} className="flex items-center"><ChevronRight size={11} className="text-muted" /><button className="hover:underline" onClick={() => setPath(crumbs.slice(0, i + 1).join("/"))}>{c}</button></span>)}
        </div>
        {err && <ErrorBox error={err} />}
        <div className="min-h-0 flex-1 overflow-auto">
          {items === null ? <Skeleton /> : items.map((it) => (
            <button key={it.path} onClick={() => setPath(it.path)} className={cls("flex w-full items-center gap-2 px-3 py-1 text-left text-[13px] hover:bg-surface2", file?.path === it.path && "bg-accent/15")}>
              {it.type === "dir" ? <Folder size={14} className="text-accent" /> : <File size={14} className="text-muted" />}
              <span className="flex-1 truncate">{it.name}</span>
              {it.type === "file" && <span className="text-[11px] text-muted">{bytes(it.size)}</span>}
            </button>
          ))}
        </div>
      </div>
      <div className="min-w-0 flex-1 overflow-auto">
        {file ? (
          <div>
            <div className="flex items-center justify-between border-b border-line px-3 py-1.5 text-[12px]"><span className="font-mono">{file.path}</span>{file.url && <Button size="sm" variant="ghost" icon={ExternalLink} onClick={() => openUrl(file.url!)}>GitHub</Button>}</div>
            {file.text === null ? <div className="p-4 text-xs text-muted">Binary or large file ({bytes(file.size)}). Open it on GitHub to view.</div>
              : file.path.toLowerCase().endsWith(".md") ? <div className="p-4"><Markdown source={file.text} /></div>
              : <pre className="selectable p-3 font-mono text-[12px] leading-[18px]">{file.text}</pre>}
          </div>
        ) : <Empty icon={File} title="Select a file">Browse the default branch ({branch}) without cloning.</Empty>}
      </div>
    </div>
  );
}

function decodeB64(s: string) {
  const bin = atob(s.replace(/\n/g, ""));
  const bytes = Uint8Array.from(bin, (c) => c.charCodeAt(0));
  return new TextDecoder("utf-8", { fatal: false }).decode(bytes);
}
