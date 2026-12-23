// SPDX-License-Identifier: Apache-2.0
// Application chrome: title bar with workspace tabs, sidebar, status bar,
// toasts, notification center and background-operation center.
import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  Activity, ArrowDown, ArrowUp, Bell, Bot, CheckCircle2, ChevronLeft, ChevronRight, CircleAlert, Cloud, FolderOpen, FolderTree, GitBranch,
  GitCommitHorizontal, GitPullRequest, HeartPulse, History, Info, ListChecks, Loader2, Minus, Plus, Rocket, Search, Settings, Square, Terminal,
  TriangleAlert, UploadCloud, X, Workflow,
} from "lucide-react";
import { useApp, type View } from "../store";
import { cls } from "../lib/format";
import { IconButton, Kbd } from "./ui";
import logo from "../assets/logo.svg";

const win = () => getCurrentWindow();

export async function pickFolder(): Promise<string | null> {
  const r = await openDialog({ directory: true, multiple: false, title: "Open folder" });
  return typeof r === "string" ? r : null;
}

export function TitleBar() {
  const { workspaces, active, setActive, closeWorkspace, openWorkspace, setPaletteOpen } = useApp();
  const [max, setMax] = useState(false);
  useEffect(() => {
    win().isMaximized().then(setMax).catch(() => {});
    const un = win().onResized(() => win().isMaximized().then(setMax).catch(() => {}));
    return () => { un.then((f) => f()); };
  }, []);
  return (
    <div className="drag-region flex h-9 shrink-0 select-none items-center border-b border-line bg-sidebar" data-tauri-drag-region>
      <div className="flex items-center gap-2 pl-3 pr-2" data-tauri-drag-region>
        <img src={logo} alt="" className="h-4 w-4" />
        <span className="text-[12px] font-semibold tracking-wide text-muted" data-tauri-drag-region>GitDrop</span>
      </div>
      <div className="flex min-w-0 flex-1 items-end gap-px self-stretch overflow-x-auto pt-1.5" data-tauri-drag-region style={{ WebkitAppRegion: "drag" } as never}>
        {workspaces.map((w) => (
          <div
            key={w.root}
            style={{ WebkitAppRegion: "no-drag" } as never}
            className={cls(
              "group flex max-w-52 shrink-0 cursor-default items-center gap-1.5 rounded-t-md border border-b-0 px-2.5 text-[12px]",
              active?.root === w.root ? "h-full border-line bg-bg text-fg" : "h-[calc(100%-2px)] border-transparent text-muted hover:bg-surface2",
            )}
            onMouseDown={(e) => { if (e.button === 1) closeWorkspace(w.root); }}
            onClick={() => setActive(w.root)}
            title={w.root}
          >
            {w.isRepo ? <GitBranch size={12} /> : <FolderOpen size={12} />}
            <span className="truncate">{w.name}</span>
            <button aria-label={`Close ${w.name}`} className="rounded p-0.5 opacity-0 hover:bg-surface2 group-hover:opacity-100" onClick={(e) => { e.stopPropagation(); closeWorkspace(w.root); }}>
              <X size={11} />
            </button>
          </div>
        ))}
        <button
          style={{ WebkitAppRegion: "no-drag" } as never}
          aria-label="Open folder"
          title="Open folder (Ctrl+O)"
          className="mb-1 ml-1 self-center rounded p-1 text-muted hover:bg-surface2 hover:text-fg"
          onClick={async () => { const p = await pickFolder(); if (p) openWorkspace(p); }}
        >
          <Plus size={14} />
        </button>
      </div>
      <button
        style={{ WebkitAppRegion: "no-drag" } as never}
        onClick={() => setPaletteOpen(true)}
        className="mx-2 hidden h-6 w-64 items-center gap-2 rounded-md border border-line bg-bg px-2 text-[12px] text-muted hover:border-accent/50 md:flex"
      >
        <Search size={12} /> <span className="flex-1 text-left">Search commands, files…</span> <Kbd>Ctrl K</Kbd>
      </button>
      <div className="flex self-stretch" style={{ WebkitAppRegion: "no-drag" } as never}>
        <button aria-label="Minimize" className="flex w-11 items-center justify-center text-muted hover:bg-surface2" onClick={() => win().minimize()}>
          <Minus size={14} />
        </button>
        <button aria-label={max ? "Restore" : "Maximize"} className="flex w-11 items-center justify-center text-muted hover:bg-surface2" onClick={() => win().toggleMaximize()}>
          <Square size={11} />
        </button>
        <button aria-label="Close" className="flex w-11 items-center justify-center text-muted hover:bg-err hover:text-white" onClick={() => win().close()}>
          <X size={15} />
        </button>
      </div>
    </div>
  );
}

export const NAV: { id: View; label: string; icon: typeof FolderTree; group: string; dev?: boolean; key?: string }[] = [
  { id: "explorer", label: "Explorer", icon: FolderTree, group: "Workspace", key: "1" },
  { id: "changes", label: "Changes", icon: GitCommitHorizontal, group: "Workspace", key: "2" },
  { id: "history", label: "History", icon: History, group: "Workspace", key: "3" },
  { id: "branches", label: "Branches & Remotes", icon: GitBranch, group: "Workspace", key: "4" },
  { id: "publish", label: "Publish", icon: UploadCloud, group: "GitHub", key: "5" },
  { id: "github", label: "GitHub", icon: GitPullRequest, group: "GitHub", key: "6" },
  { id: "cicd", label: "CI/CD & Releases", icon: Rocket, group: "GitHub", key: "7" },
  { id: "activity", label: "Activity", icon: Activity, group: "Operations", key: "8" },
  { id: "notifications", label: "Notifications", icon: Bell, group: "Operations" },
  { id: "automation", label: "Automation", icon: Workflow, group: "Operations", dev: true },
  { id: "tasks", label: "Tasks", icon: Terminal, group: "Operations", dev: true },
  { id: "health", label: "Health", icon: HeartPulse, group: "Operations", key: "9" },
];

export function Sidebar() {
  const { view, setView, sidebarCollapsed: c, setSidebarCollapsed, status, mode, accounts } = useApp();
  const changes = status?.entries.length ?? 0;
  const groups = [...new Set(NAV.map((n) => n.group))];
  const acct = accounts?.accounts.find((a) => a.login === accounts.active);
  return (
    <nav aria-label="Main" className={cls("flex shrink-0 flex-col border-r border-line bg-sidebar transition-[width]", c ? "w-12" : "w-52")}>
      <div className="flex-1 overflow-y-auto overflow-x-hidden py-2">
        {groups.map((g) => (
          <div key={g} className="mb-2">
            {!c && <div className="px-4 pb-1 pt-2 text-[10px] font-semibold uppercase tracking-wider text-muted/70">{g}</div>}
            {NAV.filter((n) => n.group === g && (mode === "developer" || !n.dev)).map((n) => (
              <button
                key={n.id}
                onClick={() => setView(n.id)}
                title={c ? n.label : undefined}
                aria-current={view === n.id ? "page" : undefined}
                className={cls(
                  "relative mx-2 flex h-8 w-[calc(100%-16px)] items-center gap-2.5 rounded-md px-2 text-[13px] transition-colors",
                  view === n.id ? "bg-accent/15 text-fg" : "text-muted hover:bg-surface2 hover:text-fg",
                )}
              >
                {view === n.id && <span className="absolute left-0 h-4 w-0.5 rounded bg-accent" />}
                <n.icon size={16} className={view === n.id ? "text-accent" : ""} />
                {!c && <span className="flex-1 truncate text-left">{n.label}</span>}
                {!c && n.id === "changes" && changes > 0 && <span className="rounded bg-accent/20 px-1.5 text-[11px] text-accent">{changes}</span>}
              </button>
            ))}
          </div>
        ))}
      </div>
      <div className="border-t border-line p-2">
        <button
          onClick={() => setView("settings")}
          className={cls("flex h-8 w-full items-center gap-2.5 rounded-md px-2 text-[13px]", view === "settings" ? "bg-accent/15 text-fg" : "text-muted hover:bg-surface2 hover:text-fg")}
          title="Settings"
        >
          {acct ? <img src={acct.avatarUrl} alt="" className="h-4 w-4 rounded-full" /> : <Settings size={16} />}
          {!c && <span className="truncate">{acct ? acct.login : "Settings"}</span>}
        </button>
        <button onClick={() => setSidebarCollapsed(!c)} className="mt-1 flex h-7 w-full items-center justify-center rounded-md text-muted hover:bg-surface2" aria-label={c ? "Expand sidebar" : "Collapse sidebar"}>
          {c ? <ChevronRight size={14} /> : <ChevronLeft size={14} />}
        </button>
      </div>
    </nav>
  );
}

export function StatusBar() {
  const { active, status, ops, notices, markNoticesRead, clearNotices, setView, accounts } = useApp();
  const [panel, setPanel] = useState<"ops" | "notices" | null>(null);
  const running = ops.filter((o) => !o.done);
  const unread = notices.filter((n) => !n.read).length;
  return (
    <div className="relative flex h-6 shrink-0 items-center gap-3 border-t border-line bg-sidebar px-3 text-[11px] text-muted">
      {active ? (
        <>
          {status ? (
            <button className="flex items-center gap-1 hover:text-fg" onClick={() => setView("branches")} title="Branches">
              <GitBranch size={12} />
              {status.detached ? "detached HEAD" : status.branch}
              {status.upstream && (
                <span className="ml-1 flex items-center gap-0.5">
                  <ArrowUp size={10} />{status.ahead} <ArrowDown size={10} />{status.behind}
                </span>
              )}
            </button>
          ) : (
            <span className="flex items-center gap-1"><FolderOpen size={12} /> {active.isRepo ? "…" : "Not a Git repository"}</span>
          )}
          {status && (
            <button className="hover:text-fg" onClick={() => setView("changes")}>
              {status.entries.length ? `${status.entries.length} change${status.entries.length > 1 ? "s" : ""}` : "clean"}
            </button>
          )}
          {status?.merging && <span className="text-warn">merging</span>}
          {active.project.labels.length > 0 && <span className="hidden truncate md:inline">{active.project.labels.filter((l) => l !== "Git repository").join(" · ")}</span>}
        </>
      ) : (
        <span>No folder open</span>
      )}
      <div className="flex-1" />
      <button className="flex items-center gap-1 hover:text-fg" onClick={() => setPanel(panel === "ops" ? null : "ops")} aria-label="Background operations">
        {running.length > 0 ? <Loader2 size={12} className="animate-spin text-accent" /> : <ListChecks size={12} />}
        {running.length > 0 ? `${running.length} running` : "Idle"}
      </button>
      <button className="flex items-center gap-1 hover:text-fg" onClick={() => setView("settings")}>
        <Cloud size={12} /> {accounts?.active ?? "Not signed in"}
      </button>
      <button className="relative flex items-center hover:text-fg" aria-label="Notifications" onClick={() => { setPanel(panel === "notices" ? null : "notices"); markNoticesRead(); }}>
        <Bell size={12} />
        {unread > 0 && <span className="absolute -right-1.5 -top-1 h-2 w-2 rounded-full bg-accent" />}
      </button>
      {panel && (
        <div className="absolute bottom-7 right-2 z-40 max-h-96 w-96 overflow-auto rounded-lg border border-line bg-surface shadow-2xl">
          <div className="flex items-center justify-between border-b border-line px-3 py-2 text-[12px] font-semibold text-fg">
            {panel === "ops" ? "Background operations" : "Notifications"}
            <div className="flex gap-1">
              {panel === "notices" && notices.length > 0 && <button className="text-[11px] text-muted hover:text-fg" onClick={clearNotices}>Clear</button>}
              <IconButton icon={X} label="Close" onClick={() => setPanel(null)} />
            </div>
          </div>
          {panel === "ops" ? (
            ops.length === 0 ? <div className="p-4 text-center text-muted">No recent operations</div> : (
              ops.map((o) => (
                <div key={o.id} className="flex items-start gap-2 border-b border-line/50 px-3 py-2 text-[12px] text-fg">
                  {!o.done ? <Loader2 size={13} className="mt-0.5 animate-spin text-accent" /> : o.error ? <CircleAlert size={13} className="mt-0.5 text-err" /> : <CheckCircle2 size={13} className="mt-0.5 text-ok" />}
                  <div className="min-w-0 flex-1">
                    <div>{o.label}</div>
                    {o.error && <div className="selectable truncate text-err" title={o.error}>{o.error}</div>}
                  </div>
                </div>
              ))
            )
          ) : notices.length === 0 ? <div className="p-4 text-center text-muted">You're all caught up</div> : (
            notices.map((n) => (
              <div key={n.id} className="flex items-start gap-2 border-b border-line/50 px-3 py-2 text-[12px] text-fg">
                <ToastIcon kind={n.kind} />
                <div className="min-w-0 flex-1">
                  <div>{n.title}</div>
                  {n.detail && <div className="selectable line-clamp-3 whitespace-pre-wrap text-muted">{n.detail}</div>}
                  <div className="text-[10px] text-muted">{new Date(n.ts).toLocaleTimeString()}</div>
                </div>
              </div>
            ))
          )}
        </div>
      )}
    </div>
  );
}

function ToastIcon({ kind }: { kind: string }) {
  if (kind === "success") return <CheckCircle2 size={14} className="mt-0.5 shrink-0 text-ok" />;
  if (kind === "error") return <CircleAlert size={14} className="mt-0.5 shrink-0 text-err" />;
  if (kind === "warning") return <TriangleAlert size={14} className="mt-0.5 shrink-0 text-warn" />;
  return <Info size={14} className="mt-0.5 shrink-0 text-accent" />;
}

export function Toasts() {
  const { toasts, dismissToast } = useApp();
  return (
    <div className="pointer-events-none fixed bottom-9 right-3 z-50 flex w-96 flex-col gap-2" aria-live="polite">
      {toasts.map((t) => (
        <div key={t.id} className="pointer-events-auto flex items-start gap-2 rounded-lg border border-line bg-surface p-3 shadow-2xl">
          <ToastIcon kind={t.kind} />
          <div className="min-w-0 flex-1">
            <div className="text-[13px] font-medium">{t.title}</div>
            {t.detail && <div className="selectable mt-0.5 max-h-40 overflow-auto whitespace-pre-wrap break-words text-[12px] text-muted">{t.detail}</div>}
            {t.action && (
              <button className="mt-1.5 text-[12px] font-medium text-accent hover:underline" onClick={() => { t.action!.run(); dismissToast(t.id); }}>
                {t.action.label}
              </button>
            )}
          </div>
          <IconButton icon={X} label="Dismiss" onClick={() => dismissToast(t.id)} />
        </div>
      ))}
    </div>
  );
}

export { Bot };
