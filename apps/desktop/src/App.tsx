// SPDX-License-Identifier: Apache-2.0
import { lazy, Suspense, useEffect } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { listen } from "@tauri-apps/api/event";
import { useApp, type View } from "./store";
import { Sidebar, StatusBar, TitleBar, Toasts, NAV, pickFolder } from "./components/shell";
import { CommandPalette } from "./components/widgets";
import { DialogHost, Skeleton, confirmDialog } from "./components/ui";
import Welcome from "./views/Welcome";
import { api } from "./api";

const Explorer = lazy(() => import("./views/Explorer"));
const Changes = lazy(() => import("./views/Changes"));
const History = lazy(() => import("./views/History"));
const Branches = lazy(() => import("./views/Branches"));
const Publish = lazy(() => import("./views/Publish"));
const GitHub = lazy(() => import("./views/GitHub"));
const CICD = lazy(() => import("./views/CICD"));
const ActivityView = lazy(() => import("./views/Activity"));
const Notifications = lazy(() => import("./views/Notifications"));
const Automation = lazy(() => import("./views/Automation"));
const Tasks = lazy(() => import("./views/Tasks"));
const Health = lazy(() => import("./views/Health"));
const SettingsView = lazy(() => import("./views/Settings"));

const VIEWS: Record<View, React.ComponentType> = {
  explorer: Explorer, changes: Changes, history: History, branches: Branches, publish: Publish, github: GitHub, cicd: CICD,
  activity: ActivityView, notifications: Notifications, automation: Automation, tasks: Tasks, health: Health, settings: SettingsView,
};

/** Views that work without an open workspace. */
const GLOBAL_VIEWS = new Set<View>(["settings", "notifications", "automation", "activity", "github"]);

export default function App() {
  const app = useApp();
  const { view, active, setView, setPaletteOpen, openWorkspace, bump } = app;

  // Keyboard shortcuts.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      if (mod && e.key.toLowerCase() === "k") { e.preventDefault(); setPaletteOpen(true); }
      else if (mod && e.key.toLowerCase() === "o") { e.preventDefault(); pickFolder().then((p) => { if (p) openWorkspace(p); }); }
      else if (mod && e.key === ",") { e.preventDefault(); setView("settings"); }
      else if (e.key === "F5") { e.preventDefault(); bump(); }
      else if (mod && /^[1-9]$/.test(e.key)) {
        const n = NAV.find((x) => x.key === e.key);
        if (n) { e.preventDefault(); setView(n.id); }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // Dropping a folder on the window opens it (dropping onto the explorer imports files; handled there).
  useEffect(() => {
    const un = getCurrentWebview().onDragDropEvent(async (e) => {
      if (e.payload.type !== "drop") return;
      if ((window as any).__gitdropExplorerDrop) return; // explorer is handling it
      for (const p of e.payload.paths) {
        try {
          await api.openWorkspace(p);
          await openWorkspace(p);
          setView("publish");
        } catch {
          /* not a folder */
        }
      }
    });
    return () => { un.then((f) => f()); };
  }, []);

  // Automation approvals can arrive at any time.
  useEffect(() => {
    const un = listen<{ id: string; prompt: string; root: string }>("automation://approval", async (e) => {
      const ok = await confirmDialog({ title: "Automation needs your approval", body: <div><p>{e.payload.prompt}</p><p className="mt-2 text-xs text-muted">Workspace: {e.payload.root}</p></div>, confirm: "Approve" });
      api.respondApproval(e.payload.id, ok).catch(() => {});
    });
    return () => { un.then((f) => f()); };
  }, []);

  const Current = VIEWS[view];
  const showWelcome = !active && !GLOBAL_VIEWS.has(view);
  return (
    <div className="flex h-full flex-col">
      <TitleBar />
      <div className="flex min-h-0 flex-1">
        <Sidebar />
        <main className="min-w-0 flex-1 overflow-hidden bg-bg">
          {showWelcome ? (
            <Welcome />
          ) : (
            <Suspense fallback={<Skeleton rows={10} />}>
              <Current key={`${view}:${active?.root ?? ""}`} />
            </Suspense>
          )}
        </main>
      </div>
      <StatusBar />
      <Toasts />
      <CommandPalette />
      <DialogHost />
    </div>
  );
}
