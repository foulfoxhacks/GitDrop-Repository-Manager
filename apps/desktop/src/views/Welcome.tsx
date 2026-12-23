// SPDX-License-Identifier: Apache-2.0
import { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Download, FolderOpen, FolderPlus, Pin, PinOff, TriangleAlert, X } from "lucide-react";
import { api, errText } from "../api";
import { useApp } from "../store";
import { pickFolder } from "../components/shell";
import { Button, Field, Input, Modal } from "../components/ui";
import { ago, baseName } from "../lib/format";
import logo from "../assets/logo.svg";
import type { RecentWorkspace } from "../types";

export function CloneDialog({ open, onClose, initialUrl = "" }: { open: boolean; onClose: () => void; initialUrl?: string }) {
  const { openWorkspace, run } = useApp();
  const [url, setUrl] = useState(initialUrl);
  const [parent, setParent] = useState("");
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => { if (open) { setUrl(initialUrl); setName(""); } }, [open, initialUrl]);
  const fullUrl = /^[\w.-]+\/[\w.-]+$/.test(url.trim()) ? `https://github.com/${url.trim()}.git` : url.trim();
  const derived = name || baseName(fullUrl.replace(/\.git$/, "").replace(/\/$/, ""));
  const dest = parent && derived ? `${parent.replace(/[\\/]$/, "")}\\${derived}` : "";
  const go = async () => {
    setBusy(true);
    const r = await run(`Cloning ${derived}`, () => api.clone(fullUrl, dest), { success: `Cloned ${derived}` });
    setBusy(false);
    if (r) { onClose(); openWorkspace(r); }
  };
  return (
    <Modal open={open} onClose={onClose} title="Clone repository" footer={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" loading={busy} disabled={!fullUrl || !dest} onClick={go}>Clone</Button></>}>
      <div className="space-y-3">
        <Field label="Repository URL or owner/name" hint="HTTPS, SSH or owner/name for GitHub. Private repositories use your signed-in account.">
          <Input value={url} onChange={(e) => setUrl(e.target.value)} placeholder="foulfoxhacks/GitDrop-Repository-Manager" />
        </Field>
        <Field label="Parent folder">
          <div className="flex gap-2">
            <Input value={parent} onChange={(e) => setParent(e.target.value)} placeholder="C:\\Users\\you\\Projects" />
            <Button icon={FolderOpen} onClick={async () => { const p = await pickFolder(); if (p) setParent(p); }}>Browse</Button>
          </div>
        </Field>
        <Field label="Folder name">
          <Input value={name} onChange={(e) => setName(e.target.value)} placeholder={derived || "repository"} />
        </Field>
        {dest && <div className="text-xs text-muted">Will clone into <span className="selectable font-mono">{dest}</span></div>}
      </div>
    </Modal>
  );
}

export default function Welcome() {
  const { openWorkspace, run, setView, accounts } = useApp();
  const [recent, setRecent] = useState<RecentWorkspace[]>([]);
  const [env, setEnv] = useState<{ git: string | null; lfs: string | null } | null>(null);
  const [clone, setClone] = useState(false);
  const load = () => api.recent().then(setRecent).catch(() => {});
  useEffect(() => { load(); api.gitEnv().then(setEnv).catch(() => {}); }, []);

  const initNew = async () => {
    const r = await openDialog({ directory: true, title: "Choose a folder to initialize" });
    if (typeof r !== "string") return;
    const ok = await run("Initializing repository", () => api.init(r, "main"), { success: "Repository initialized" });
    if (ok !== undefined) openWorkspace(r);
  };

  return (
    <div className="h-full overflow-auto">
      <div className="mx-auto flex max-w-3xl flex-col gap-8 px-6 py-12">
        <div className="flex items-center gap-4">
          <img src={logo} alt="GitDrop logo" className="h-16 w-16" />
          <div>
            <h1 className="text-2xl font-semibold">GitDrop</h1>
            <p className="text-muted">Explore. Develop. Automate. Publish.</p>
          </div>
        </div>
        {env && !env.git && (
          <div className="flex items-start gap-2 rounded-lg border border-warn/40 bg-warn/10 p-3 text-[13px] text-warn">
            <TriangleAlert size={16} className="mt-0.5" />
            <div>Git was not found on this computer. Install it from git-scm.com, then restart GitDrop. File browsing still works.</div>
          </div>
        )}
        <div className="grid gap-3 sm:grid-cols-3">
          {[
            { icon: FolderOpen, title: "Open folder", desc: "Browse a project or an existing repository", run: async () => { const p = await pickFolder(); if (p) openWorkspace(p); } },
            { icon: Download, title: "Clone repository", desc: "From GitHub or any Git URL", run: () => setClone(true) },
            { icon: FolderPlus, title: "New repository", desc: "Initialize Git in a folder", run: initNew },
          ].map((c) => (
            <button key={c.title} onClick={c.run} className="flex flex-col items-start gap-2 rounded-lg border border-line bg-surface p-4 text-left transition-colors hover:border-accent/60">
              <c.icon size={20} className="text-accent" />
              <div className="font-semibold">{c.title}</div>
              <div className="text-xs text-muted">{c.desc}</div>
            </button>
          ))}
        </div>
        <div className="rounded-lg border border-dashed border-line p-5 text-center text-[13px] text-muted">
          Drag a project folder onto this window to open it and start the one-click GitHub publish flow.
        </div>
        {!accounts?.active && (
          <div className="flex items-center justify-between rounded-lg border border-line bg-surface p-3 text-[13px]">
            <span>Connect your GitHub account to publish repositories and see CI, pull requests and releases.</span>
            <Button variant="primary" onClick={() => setView("settings")}>Connect GitHub</Button>
          </div>
        )}
        <div>
          <h2 className="mb-2 text-xs font-semibold uppercase tracking-wider text-muted">Recent</h2>
          {recent.length === 0 ? (
            <div className="text-[13px] text-muted">Folders you open will appear here.</div>
          ) : (
            <div className="divide-y divide-line rounded-lg border border-line bg-surface">
              {recent.map((r) => (
                <div key={r.path} className="group flex items-center gap-3 px-3 py-2">
                  <button className="min-w-0 flex-1 text-left" onClick={() => openWorkspace(r.path)}>
                    <div className="truncate font-medium">{r.name}</div>
                    <div className="truncate text-xs text-muted">{r.path}</div>
                  </button>
                  <span className="text-xs text-muted">{ago(r.lastOpened)}</span>
                  <button aria-label={r.pinned ? "Unpin" : "Pin"} className="rounded p-1 text-muted hover:text-fg" onClick={() => api.pinWorkspace(r.path, !r.pinned).then(load)}>
                    {r.pinned ? <PinOff size={14} /> : <Pin size={14} />}
                  </button>
                  <button aria-label="Remove from list" className="rounded p-1 text-muted opacity-0 hover:text-fg group-hover:opacity-100" onClick={() => api.forgetWorkspace(r.path).then(load).catch((e) => alert(errText(e)))}>
                    <X size={14} />
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
        <div className="text-center text-[11px] text-muted">GitDrop by FoulFoxHacks · Apache-2.0 · No telemetry</div>
      </div>
      <CloneDialog open={clone} onClose={() => setClone(false)} />
    </div>
  );
}
