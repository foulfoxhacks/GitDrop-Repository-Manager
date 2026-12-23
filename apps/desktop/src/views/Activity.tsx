// SPDX-License-Identifier: Apache-2.0
// Unified activity timeline (local Git, GitHub, builds, automation, notifications).
import { useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Activity as ActivityIcon, CheckCircle2, CircleAlert, Cloud, Download, Info, Laptop, RefreshCw, Trash2, Workflow } from "lucide-react";
import { api, errText } from "../api";
import { useApp } from "../store";
import { Button, Empty, ErrorBox, Header, Input, Select, Skeleton, confirmDialog } from "../components/ui";
import { ago, cls, fullDate } from "../lib/format";
import type { EventRecord } from "../types";

const KINDS = [
  { v: "", l: "All events" }, { v: "commit", l: "Commits" }, { v: "push", l: "Pushes" }, { v: "pull", l: "Pulls" }, { v: "branch", l: "Branches" },
  { v: "workflow", l: "CI workflows" }, { v: "pr", l: "Pull requests" }, { v: "release", l: "Releases" }, { v: "build", l: "Builds & tasks" },
  { v: "automation", l: "Automation" }, { v: "repo", l: "Repositories" }, { v: "notification", l: "Notifications" },
];

export default function Activity() {
  const { root, active, run } = useApp();
  const [events, setEvents] = useState<EventRecord[] | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [kind, setKind] = useState("");
  const [source, setSource] = useState("");
  const [st, setSt] = useState("");
  const [scope, setScope] = useState<"workspace" | "all">(active ? "workspace" : "all");
  const [q, setQ] = useState("");
  const [open, setOpen] = useState<string | null>(null);

  const repo = scope === "workspace" && active ? active.name : undefined;
  const load = () => {
    setErr(null);
    api.events({ repo, kindPrefix: kind || undefined, source: source || undefined, status: st || undefined, limit: 1000 }).then(setEvents).catch((e) => { setErr(errText(e)); setEvents([]); });
  };
  useEffect(load, [kind, source, st, scope, active?.root]);
  useEffect(() => {
    const un = listen<EventRecord>("gitdrop://event", () => load());
    return () => { un.then((f) => f()); };
  }, [kind, source, st, scope]);

  const list = useMemo(() => {
    const s = q.trim().toLowerCase();
    return (events ?? []).filter((e) => !s || e.message.toLowerCase().includes(s) || e.refId.toLowerCase().includes(s) || e.branch.toLowerCase().includes(s));
  }, [events, q]);

  const groups = useMemo(() => {
    const g: { day: string; items: EventRecord[] }[] = [];
    for (const e of list) {
      const day = new Date(e.ts).toLocaleDateString(undefined, { weekday: "long", year: "numeric", month: "short", day: "numeric" });
      if (!g.length || g[g.length - 1].day !== day) g.push({ day, items: [] });
      g[g.length - 1].items.push(e);
    }
    return g;
  }, [list]);

  const exportJson = () => {
    const blob = new Blob([JSON.stringify(list, null, 2)], { type: "application/json" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = `gitdrop-activity-${new Date().toISOString().slice(0, 10)}.json`;
    a.click();
    URL.revokeObjectURL(a.href);
  };

  return (
    <div className="flex h-full flex-col">
      <Header title="Activity" subtitle={events ? `${list.length} event(s)` : undefined} actions={<>
        {root && <Button size="sm" icon={Cloud} onClick={() => run("Syncing GitHub activity", () => api.ghSyncEvents(root), { success: "GitHub activity synced" }).then(load)}>Sync GitHub</Button>}
        <Button size="sm" icon={Download} disabled={!list.length} onClick={exportJson}>Export</Button>
        <Button size="sm" icon={Trash2} variant="danger" onClick={async () => {
          if (await confirmDialog({ title: "Clear all activity?", body: "This permanently deletes the local activity history for every workspace. Notification delivery history is kept.", confirm: "Clear history", danger: true })) { await run("Clearing activity", () => api.clearEvents()); load(); }
        }}>Clear</Button>
      </>} />
      <div className="flex flex-wrap items-center gap-2 border-b border-line px-4 py-2">
        <Input className="h-7 w-56" placeholder="Search messages, SHAs, branches" value={q} onChange={(e) => setQ(e.target.value)} />
        <Select className="h-7 text-xs" value={kind} onChange={(e) => setKind(e.target.value)}>{KINDS.map((k) => <option key={k.v} value={k.v}>{k.l}</option>)}</Select>
        <Select className="h-7 text-xs" value={source} onChange={(e) => setSource(e.target.value)}><option value="">All sources</option><option value="local">Local</option><option value="github">GitHub</option><option value="automation">Automation</option></Select>
        <Select className="h-7 text-xs" value={st} onChange={(e) => setSt(e.target.value)}><option value="">Any status</option><option value="success">Success</option><option value="error">Failed</option><option value="info">Info</option></Select>
        {active && <Select className="h-7 text-xs" value={scope} onChange={(e) => setScope(e.target.value as "workspace" | "all")}><option value="workspace">{active.name}</option><option value="all">All workspaces</option></Select>}
        <Button size="sm" variant="ghost" icon={RefreshCw} onClick={load}>Refresh</Button>
      </div>
      {err && <ErrorBox error={err} onRetry={load} />}
      <div className="min-h-0 flex-1 overflow-auto">
        {events === null ? <Skeleton rows={12} /> : list.length === 0 ? <Empty icon={ActivityIcon} title="No activity yet">Commits, pushes, CI results, releases, builds and automation runs appear here.</Empty> : (
          <div className="mx-auto max-w-4xl px-4 py-3">
            {groups.map((g) => (
              <div key={g.day} className="mb-4">
                <div className="sticky top-0 z-10 bg-bg py-1 text-xs font-semibold text-muted">{g.day}</div>
                <ol className="relative ml-2 border-l border-line">
                  {g.items.map((e) => {
                    const Icon = e.source === "github" ? Cloud : e.source === "automation" ? Workflow : Laptop;
                    const S = e.status === "error" ? CircleAlert : e.status === "success" ? CheckCircle2 : Info;
                    return (
                      <li key={e.id} className="relative pb-2 pl-5">
                        <span className={cls("absolute -left-[7px] top-1.5 flex h-3.5 w-3.5 items-center justify-center rounded-full bg-bg")}><S size={13} className={e.status === "error" ? "text-err" : e.status === "success" ? "text-ok" : "text-accent"} /></span>
                        <button className="w-full rounded-md px-2 py-1 text-left hover:bg-surface2" onClick={() => setOpen(open === e.id ? null : e.id)}>
                          <div className="flex items-center gap-2 text-[13px]">
                            <Icon size={12} className="shrink-0 text-muted" />
                            <span className="min-w-0 flex-1 truncate">{e.message}</span>
                            <span className="shrink-0 text-[11px] text-muted" title={fullDate(e.ts)}>{ago(e.ts)}</span>
                          </div>
                          <div className="pl-5 text-[11px] text-muted">{e.kind}{e.repo && ` · ${e.repo}`}{e.branch && ` · ${e.branch}`}{e.refId && <span className="font-mono"> · {e.refId.slice(0, 12)}</span>}</div>
                        </button>
                        {open === e.id && e.detail && e.detail !== "null" && <pre className="selectable ml-2 mt-1 max-h-60 overflow-auto rounded border border-line bg-surface p-2 font-mono text-[11px] text-muted">{pretty(e.detail)}</pre>}
                      </li>
                    );
                  })}
                </ol>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}

function pretty(s: string) {
  try { return JSON.stringify(JSON.parse(s), null, 2); } catch { return s; }
}
