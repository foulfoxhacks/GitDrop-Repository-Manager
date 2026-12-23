// SPDX-License-Identifier: Apache-2.0
// Global app state: open workspaces, active view, theme, toasts, background
// operations and the notification center.
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, errText } from "./api";
import type { RepoStatus, WorkspaceInfo, EventRecord, AccountsView } from "./types";

export type View =
  | "explorer" | "changes" | "history" | "branches" | "publish" | "github" | "cicd" | "activity"
  | "notifications" | "automation" | "tasks" | "health" | "settings";

export type Theme = "dark" | "light" | "contrast" | "system";
export type Mode = "guided" | "developer";

export interface Toast { id: number; kind: "info" | "success" | "error" | "warning"; title: string; detail?: string; action?: { label: string; run: () => void } }
export interface Op { id: number; label: string; started: number; done?: boolean; error?: string }
export interface Notice { id: number; ts: number; kind: Toast["kind"]; title: string; detail?: string; read: boolean }

interface Ctx {
  workspaces: WorkspaceInfo[];
  active: WorkspaceInfo | null;
  root: string | null;
  status: RepoStatus | null;
  refreshStatus: () => Promise<void>;
  openWorkspace: (path: string) => Promise<void>;
  closeWorkspace: (root: string) => void;
  setActive: (root: string) => void;
  view: View;
  setView: (v: View) => void;
  theme: Theme;
  setTheme: (t: Theme) => void;
  mode: Mode;
  setMode: (m: Mode) => void;
  sidebarCollapsed: boolean;
  setSidebarCollapsed: (b: boolean) => void;
  toast: (t: Omit<Toast, "id">) => void;
  toasts: Toast[];
  dismissToast: (id: number) => void;
  run: <T>(label: string, fn: () => Promise<T>, opts?: { success?: string; quiet?: boolean }) => Promise<T | undefined>;
  ops: Op[];
  notices: Notice[];
  markNoticesRead: () => void;
  clearNotices: () => void;
  accounts: AccountsView | null;
  refreshAccounts: () => Promise<void>;
  /** Bumped whenever repository state may have changed. */
  revision: number;
  bump: () => void;
  paletteOpen: boolean;
  setPaletteOpen: (b: boolean) => void;
  pendingPath: string | null;
  setPendingPath: (p: string | null) => void;
}

const AppCtx = createContext<Ctx | null>(null);

export function useApp(): Ctx {
  const c = useContext(AppCtx);
  if (!c) throw new Error("useApp outside provider");
  return c;
}

let nextId = 1;

export function AppProvider({ children }: { children: ReactNode }) {
  const [workspaces, setWorkspaces] = useState<WorkspaceInfo[]>([]);
  const [activeRoot, setActiveRoot] = useState<string | null>(null);
  const [status, setStatus] = useState<RepoStatus | null>(null);
  const [view, setView] = useState<View>("explorer");
  const [theme, setThemeState] = useState<Theme>("dark");
  const [mode, setModeState] = useState<Mode>("guided");
  const [sidebarCollapsed, setSidebarCollapsedState] = useState(false);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [ops, setOps] = useState<Op[]>([]);
  const [notices, setNotices] = useState<Notice[]>([]);
  const [accounts, setAccounts] = useState<AccountsView | null>(null);
  const [revision, setRevision] = useState(0);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [pendingPath, setPendingPath] = useState<string | null>(null);
  const loaded = useRef(false);

  const active = useMemo(() => workspaces.find((w) => w.root === activeRoot) ?? null, [workspaces, activeRoot]);
  const root = active ? active.repoRoot ?? active.root : null;

  const toast = useCallback((t: Omit<Toast, "id">) => {
    const id = nextId++;
    setToasts((x) => [...x.slice(-4), { ...t, id }]);
    setNotices((n) => [{ id, ts: Date.now(), kind: t.kind, title: t.title, detail: t.detail, read: false }, ...n].slice(0, 200));
    if (t.kind !== "error") setTimeout(() => setToasts((x) => x.filter((y) => y.id !== id)), t.action ? 9000 : 5000);
  }, []);
  const dismissToast = useCallback((id: number) => setToasts((x) => x.filter((y) => y.id !== id)), []);
  const bump = useCallback(() => setRevision((r) => r + 1), []);

  const run = useCallback(
    async <T,>(label: string, fn: () => Promise<T>, opts?: { success?: string; quiet?: boolean }) => {
      const id = nextId++;
      setOps((o) => [...o, { id, label, started: Date.now() }]);
      try {
        const r = await fn();
        setOps((o) => o.map((x) => (x.id === id ? { ...x, done: true } : x)));
        if (opts?.success) toast({ kind: "success", title: opts.success });
        return r;
      } catch (e) {
        const msg = errText(e);
        setOps((o) => o.map((x) => (x.id === id ? { ...x, done: true, error: msg } : x)));
        if (!opts?.quiet) toast({ kind: "error", title: `${label} failed`, detail: msg });
        return undefined;
      } finally {
        setTimeout(() => setOps((o) => o.filter((x) => x.id !== id || (!x.done && !x.error))), 8000);
      }
    },
    [toast],
  );

  const refreshStatus = useCallback(async () => {
    if (!root || !active?.isRepo) {
      setStatus(null);
      return;
    }
    try {
      setStatus(await api.status(root));
    } catch {
      setStatus(null);
    }
  }, [root, active?.isRepo]);

  const refreshAccounts = useCallback(async () => {
    try {
      setAccounts(await api.accounts());
    } catch {
      setAccounts(null);
    }
  }, []);

  const openWorkspace = useCallback(
    async (path: string) => {
      try {
        const info = await api.openWorkspace(path);
        setWorkspaces((ws) => (ws.some((w) => w.root === info.root) ? ws.map((w) => (w.root === info.root ? info : w)) : [...ws, info]));
        setActiveRoot(info.root);
        setView((v) => (v === "settings" ? "explorer" : v));
      } catch (e) {
        toast({ kind: "error", title: "Could not open folder", detail: errText(e) });
      }
    },
    [toast],
  );

  const closeWorkspace = useCallback((r: string) => {
    setWorkspaces((ws) => {
      const rest = ws.filter((w) => w.root !== r);
      setActiveRoot((cur) => (cur === r ? rest[rest.length - 1]?.root ?? null : cur));
      return rest;
    });
  }, []);

  // Persisted preferences
  const setTheme = (t: Theme) => {
    setThemeState(t);
    api.setSetting("ui.theme", t).catch(() => {});
  };
  const setMode = (m: Mode) => {
    setModeState(m);
    api.setSetting("ui.mode", m).catch(() => {});
  };
  const setSidebarCollapsed = (b: boolean) => {
    setSidebarCollapsedState(b);
    api.setSetting("ui.sidebarCollapsed", b ? "1" : "0").catch(() => {});
  };

  useEffect(() => {
    if (loaded.current) return;
    loaded.current = true;
    api.settings().then((s) => {
      if (s["ui.theme"]) setThemeState(s["ui.theme"] as Theme);
      if (s["ui.mode"]) setModeState(s["ui.mode"] as Mode);
      setSidebarCollapsedState(s["ui.sidebarCollapsed"] === "1");
      const open = s["ui.openWorkspaces"];
      if (open) {
        try {
          const list: string[] = JSON.parse(open);
          (async () => {
            for (const p of list) await openWorkspace(p);
            if (s["ui.activeWorkspace"]) setActiveRoot(s["ui.activeWorkspace"]);
          })();
        } catch {
          /* ignore */
        }
      }
    }).catch(() => {});
    refreshAccounts();
  }, []);

  // Remember open tabs.
  useEffect(() => {
    if (!loaded.current) return;
    api.setSetting("ui.openWorkspaces", JSON.stringify(workspaces.map((w) => w.root))).catch(() => {});
  }, [workspaces]);
  useEffect(() => {
    if (activeRoot) api.setSetting("ui.activeWorkspace", activeRoot).catch(() => {});
  }, [activeRoot]);

  // Theme application (incl. system).
  useEffect(() => {
    const apply = () => {
      const t = theme === "system" ? (window.matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark") : theme;
      document.documentElement.dataset.theme = t;
    };
    apply();
    const mq = window.matchMedia("(prefers-color-scheme: light)");
    mq.addEventListener("change", apply);
    return () => mq.removeEventListener("change", apply);
  }, [theme]);

  // Repo status refresh: on change, on focus, and on revision bumps. No polling.
  useEffect(() => {
    refreshStatus();
  }, [refreshStatus, revision]);
  useEffect(() => {
    const onFocus = () => {
      refreshStatus();
      setRevision((r) => r + 1);
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [refreshStatus]);

  // Backend events → notification center.
  useEffect(() => {
    const un: Promise<() => void>[] = [];
    un.push(
      listen<EventRecord>("gitdrop://event", (e) => {
        const ev = e.payload;
        if (ev.source === "github" && (ev.kind === "workflow.failed" || ev.kind === "workflow.succeeded")) {
          toast({ kind: ev.status === "error" ? "error" : "success", title: ev.message });
        }
      }),
    );
    un.push(
      listen<{ status: string; destination: string; error: string }[]>("gitdrop://deliveries", (e) => {
        for (const d of e.payload) {
          if (d.status === "failed") toast({ kind: "warning", title: `Notification to ${d.destination} failed`, detail: d.error });
        }
      }),
    );
    return () => {
      un.forEach((p) => p.then((f) => f()));
    };
  }, [toast]);

  const value: Ctx = {
    workspaces, active, root, status, refreshStatus, openWorkspace, closeWorkspace, setActive: setActiveRoot,
    view, setView, theme, setTheme, mode, setMode, sidebarCollapsed, setSidebarCollapsed,
    toast, toasts, dismissToast, run, ops, notices,
    markNoticesRead: () => setNotices((n) => n.map((x) => ({ ...x, read: true }))),
    clearNotices: () => setNotices([]),
    accounts, refreshAccounts, revision, bump, paletteOpen, setPaletteOpen, pendingPath, setPendingPath,
  };
  return <AppCtx.Provider value={value}>{children}</AppCtx.Provider>;
}
