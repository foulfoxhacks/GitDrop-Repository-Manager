// SPDX-License-Identifier: Apache-2.0
// Commit history with a lane graph and a commit detail panel.
import { useCallback, useEffect, useMemo, useState } from "react";
import { ClipboardCopy, GitBranch, History as HistoryIcon, Search, Tag } from "lucide-react";
import { api, errText } from "../api";
import { useApp } from "../store";
import { Badge, Button, Checkbox, Empty, ErrorBox, Header, IconButton, Input, NeedsRepo, Skeleton, promptDialog } from "../components/ui";
import { DiffView, VirtualList } from "../components/widgets";
import { computeGraph, LANE_COLORS } from "../lib/graph";
import { ago, cls, fullDate } from "../lib/format";
import type { Commit, CommitDetail } from "../types";

const ROW = 30;
const LANE_W = 14;

export default function History() {
  const { active, root, revision, run, bump, toast } = useApp();
  const [commits, setCommits] = useState<Commit[] | null>(null);
  const [all, setAll] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [sel, setSel] = useState<string | null>(null);
  const [detail, setDetail] = useState<CommitDetail | null>(null);
  const [fileDiff, setFileDiff] = useState<{ path: string; diff: string } | null>(null);
  const [more, setMore] = useState(true);

  const load = useCallback(async (append = false) => {
    if (!root) return;
    try {
      setError(null);
      const skip = append ? commits?.length ?? 0 : 0;
      const r = await api.log(root, 400, skip, all);
      setMore(r.length === 400);
      setCommits((c) => (append && c ? [...c, ...r] : r));
    } catch (e) {
      setError(errText(e));
      setCommits([]);
    }
  }, [root, all, commits?.length]);
  useEffect(() => { load(false); }, [root, all, revision]);

  useEffect(() => {
    setDetail(null); setFileDiff(null);
    if (root && sel) api.show(root, sel).then(setDetail).catch((e) => setError(errText(e)));
  }, [sel, root]);

  const visible = useMemo(() => {
    if (!commits) return [];
    const q = filter.trim().toLowerCase();
    if (!q) return commits;
    return commits.filter((c) => c.subject.toLowerCase().includes(q) || c.author.toLowerCase().includes(q) || c.sha.startsWith(q));
  }, [commits, filter]);
  const graph = useMemo(() => computeGraph(visible), [visible]);
  const maxLanes = Math.min(Math.max(1, ...graph.map((g) => Math.max(g.lanesBefore.length, g.lanesAfter.length, g.lane + 1))), 12);

  if (!active?.isRepo || !root) return <NeedsRepo />;

  const row = (c: Commit, i: number) => {
    const g = graph[i];
    const w = maxLanes * LANE_W + 8;
    return (
      <div key={c.sha} onClick={() => setSel(c.sha)} className={cls("flex h-[30px] cursor-default items-center gap-2 pr-3 text-[13px]", sel === c.sha ? "bg-accent/20" : "hover:bg-surface2")}>
        <svg width={w} height={ROW} className="shrink-0">
          {g && (() => {
            const x = (l: number) => l * LANE_W + 10;
            const col = (l: number) => LANE_COLORS[l % LANE_COLORS.length];
            const mid = ROW / 2;
            const parts: React.ReactNode[] = [];
            g.lanesBefore.forEach((s, l) => {
              if (!s || l >= maxLanes) return;
              if (s === c.sha) parts.push(<path key={`in${l}`} d={`M ${x(l)} 0 C ${x(l)} ${mid}, ${x(g.lane)} 0, ${x(g.lane)} ${mid}`} stroke={col(l)} strokeWidth={1.6} fill="none" />);
              else if (g.lanesAfter[l] === s) parts.push(<line key={`p${l}`} x1={x(l)} y1={0} x2={x(l)} y2={ROW} stroke={col(l)} strokeWidth={1.6} />);
            });
            g.parentLanes.forEach((pl, k) => {
              if (pl >= maxLanes) return;
              parts.push(<path key={`out${k}`} d={`M ${x(g.lane)} ${mid} C ${x(g.lane)} ${ROW}, ${x(pl)} ${mid}, ${x(pl)} ${ROW}`} stroke={col(pl)} strokeWidth={1.6} fill="none" />);
            });
            parts.push(<circle key="dot" cx={x(Math.min(g.lane, maxLanes - 1))} cy={mid} r={4} fill={col(g.lane)} stroke="var(--gd-bg)" strokeWidth={1.5} />);
            return parts;
          })()}
        </svg>
        <div className="flex min-w-0 flex-1 items-center gap-1.5">
          {c.refs.map((r) => (
            <Badge key={r} tone={r.startsWith("tag:") ? "warn" : r.includes("HEAD") ? "accent" : r.includes("/") ? "muted" : "ok"} className="shrink-0">
              {r.startsWith("tag:") ? <Tag size={10} /> : <GitBranch size={10} />}{r.replace("tag: ", "").replace("HEAD -> ", "")}
            </Badge>
          ))}
          <span className="truncate">{c.subject}</span>
        </div>
        <span className="hidden w-32 truncate text-xs text-muted lg:block">{c.author}</span>
        <span className="w-20 text-right text-xs text-muted" title={fullDate(c.date * 1000)}>{ago(c.date * 1000)}</span>
        <span className="w-16 text-right font-mono text-xs text-muted">{c.short}</span>
      </div>
    );
  };

  return (
    <div className="flex h-full flex-col">
      <Header title="History" subtitle={commits ? `${commits.length}${more ? "+" : ""} commits` : undefined}
        actions={<>
          <div className="relative w-56"><Search size={13} className="absolute left-2 top-2.5 text-muted" /><Input className="h-7 pl-7" placeholder="Filter by message, author, SHA" value={filter} onChange={(e) => setFilter(e.target.value)} /></div>
          <Checkbox checked={all} onChange={setAll} label="All branches" />
        </>} />
      {error && <ErrorBox error={error} onRetry={() => load(false)} />}
      <div className="flex min-h-0 flex-1">
        <div className="flex min-w-0 flex-1 flex-col">
          {commits === null ? <Skeleton rows={14} /> : commits.length === 0 ? <Empty icon={HistoryIcon} title="No commits yet">Make your first commit in the Changes view.</Empty> : (
            <>
              <VirtualList className="min-h-0 flex-1" items={visible} rowHeight={ROW} render={row} />
              {more && !filter && <div className="border-t border-line p-1.5 text-center"><Button size="sm" onClick={() => load(true)}>Load more</Button></div>}
            </>
          )}
        </div>
        {sel && (
          <div className="flex w-[42%] min-w-80 flex-col border-l border-line">
            {!detail ? <Skeleton /> : (
              <>
                <div className="space-y-1 border-b border-line p-3">
                  <div className="selectable text-[14px] font-semibold">{detail.commit.subject}</div>
                  {detail.body && <pre className="selectable max-h-40 overflow-auto whitespace-pre-wrap text-xs text-muted">{detail.body}</pre>}
                  <div className="text-xs text-muted">{detail.commit.author} &lt;{detail.commit.email}&gt; · {fullDate(detail.commit.date * 1000)}</div>
                  <div className="flex flex-wrap items-center gap-1 pt-1">
                    <span className="selectable font-mono text-xs">{detail.commit.sha}</span>
                    <IconButton icon={ClipboardCopy} label="Copy SHA" onClick={() => { navigator.clipboard.writeText(detail.commit.sha); toast({ kind: "info", title: "SHA copied" }); }} />
                  </div>
                  <div className="flex flex-wrap gap-1 pt-1">
                    <Button size="sm" icon={GitBranch} onClick={async () => {
                      const n = await promptDialog({ title: "Create branch from commit", label: "Branch name", validate: (v) => (/\s|\.\.|~|\^|:/.test(v) ? "Invalid branch name" : null) });
                      if (n) { await run("Creating branch", () => api.createBranch(root, n, detail.commit.sha, false), { success: `Branch ${n} created` }); bump(); }
                    }}>Branch here</Button>
                    <Button size="sm" icon={Tag} onClick={async () => {
                      const n = await promptDialog({ title: "Tag this commit", label: "Tag name", placeholder: "v1.0.0" });
                      if (n) { await run("Creating tag", () => api.createTag(root, n, null, detail.commit.sha), { success: `Tag ${n} created` }); bump(); }
                    }}>Tag</Button>
                  </div>
                </div>
                <div className="max-h-56 overflow-auto border-b border-line">
                  {detail.files.map((f) => (
                    <button key={f.path} onClick={() => api.showFileDiff(root, detail.commit.sha, f.path).then((d) => setFileDiff({ path: f.path, diff: d }))}
                      className={cls("flex w-full items-center gap-2 px-3 py-1 text-left text-[12px] hover:bg-surface2", fileDiff?.path === f.path && "bg-accent/15")}>
                      <span className={cls("w-3 font-mono font-bold", f.status.startsWith("D") ? "text-err" : f.status.startsWith("A") ? "text-ok" : "text-warn")}>{f.status[0]}</span>
                      <span className="truncate">{f.path}</span>
                    </button>
                  ))}
                </div>
                <div className="min-h-0 flex-1">
                  {fileDiff ? <DiffView diff={fileDiff.diff} className="h-full" /> : <pre className="selectable h-full overflow-auto p-3 font-mono text-[11px] text-muted">{detail.stat}</pre>}
                </div>
              </>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
