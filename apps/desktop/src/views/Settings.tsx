// SPDX-License-Identifier: Apache-2.0
// Settings: appearance, mode, GitHub accounts, Git identity, privacy, about.
import { useEffect, useRef, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { CheckCircle2, ClipboardCopy, ExternalLink, LogOut, Monitor, Moon, Sun, Contrast, Terminal, UserCog, LogIn } from "lucide-react";
import { api, errText } from "../api";
import { useApp, type Theme } from "../store";
import { Badge, Button, Checkbox, Field, Header, Input, Modal, Panel, Spinner, confirmDialog } from "../components/ui";
import { IdentityDialog } from "./Changes";
import { cls } from "../lib/format";
import type { AppInfo, DeviceCode, Identity } from "../types";

export default function Settings() {
  const app = useApp();
  const { theme, setTheme, mode, setMode, accounts, refreshAccounts, run, root } = app;
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [env, setEnv] = useState<{ git: string | null; lfs: string | null } | null>(null);
  const [identity, setIdentity] = useState<Identity | null>(null);
  const [identityOpen, setIdentityOpen] = useState(false);
  const [device, setDevice] = useState(false);
  const [clientId, setClientId] = useState("");
  const [savedClientId, setSavedClientId] = useState("");

  useEffect(() => {
    api.appInfo().then(setInfo).catch(() => {});
    api.gitEnv().then(setEnv).catch(() => {});
    api.identity(root).then(setIdentity).catch(() => {});
    api.settings().then((s) => { setClientId(s["github.clientId"] ?? ""); setSavedClientId(s["github.clientId"] ?? ""); }).catch(() => {});
    refreshAccounts();
  }, []);

  const themes: { v: Theme; l: string; icon: typeof Sun }[] = [
    { v: "dark", l: "Dark", icon: Moon }, { v: "light", l: "Light", icon: Sun }, { v: "contrast", l: "High contrast", icon: Contrast }, { v: "system", l: "System", icon: Monitor },
  ];

  return (
    <div className="flex h-full flex-col">
      <Header title="Settings" />
      <div className="min-h-0 flex-1 overflow-auto">
        <div className="mx-auto max-w-3xl space-y-4 p-4">
          <Panel title="GitHub accounts">
            <div className="space-y-2 p-3">
              {accounts?.accounts.length ? accounts.accounts.map((a) => (
                <div key={a.login} className="flex items-center gap-3 rounded-md border border-line p-2">
                  <img src={a.avatarUrl} alt="" className="h-8 w-8 rounded-full" />
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2 text-[13px] font-medium">{a.name ?? a.login} <span className="text-muted">@{a.login}</span>{accounts.active === a.login && <Badge tone="ok">active</Badge>}</div>
                    <div className="text-xs text-muted">via {a.method === "gh-cli" ? "GitHub CLI token" : a.method === "device-flow" ? "browser sign-in" : a.method} · token stored in the OS credential vault</div>
                  </div>
                  {accounts.active !== a.login && <Button size="sm" onClick={() => run("Switching account", () => api.setActiveAccount(a.login)).then(refreshAccounts)}>Use</Button>}
                  <Button size="sm" variant="danger" icon={LogOut} onClick={async () => {
                    if (await confirmDialog({ title: `Sign out ${a.login}?`, body: "The token is removed from this computer's credential vault. To revoke it completely, also remove it from GitHub's authorized applications.", confirm: "Sign out", danger: true })) { await run("Signing out", () => api.signOut(a.login)); refreshAccounts(); }
                  }}>Sign out</Button>
                </div>
              )) : <div className="text-[13px] text-muted">No account connected.</div>}
              <div className="flex flex-wrap gap-2 pt-1">
                <Button variant="primary" icon={LogIn} disabled={!accounts?.deviceFlowAvailable} title={accounts?.deviceFlowAvailable ? undefined : "Set an OAuth App client ID below to enable browser sign-in"} onClick={() => setDevice(true)}>Sign in with browser</Button>
                <Button icon={Terminal} disabled={!accounts?.ghCliAvailable} title={accounts?.ghCliAvailable ? "Copy the token from `gh auth token` into the OS vault" : "GitHub CLI (gh) is not installed or not signed in"} onClick={() => run("Importing GitHub CLI login", () => api.importGhCli(), { success: "Signed in with GitHub CLI token" }).then(refreshAccounts)}>Use GitHub CLI login</Button>
              </div>
              <details className="pt-2">
                <summary className="cursor-pointer text-xs text-muted">Advanced: OAuth App client ID</summary>
                <div className="mt-2 space-y-2 text-xs text-muted">
                  <p>Browser sign-in uses GitHub's device flow with a public OAuth App client ID (no secret). Builds may ship with one; you can also register your own OAuth App at github.com/settings/developers with “Enable Device Flow” checked.</p>
                  <div className="flex gap-2">
                    <Input value={clientId} onChange={(e) => setClientId(e.target.value.trim())} placeholder="Ov23li…" />
                    <Button disabled={clientId === savedClientId || (!!clientId && !/^[A-Za-z0-9._-]{8,64}$/.test(clientId))} onClick={async () => { await run("Saving client ID", () => api.setSetting("github.clientId", clientId), { success: "Client ID saved" }); setSavedClientId(clientId); refreshAccounts(); }}>Save</Button>
                  </div>
                </div>
              </details>
            </div>
          </Panel>

          <Panel title="Appearance">
            <div className="space-y-3 p-3">
              <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
                {themes.map((t) => (
                  <button key={t.v} onClick={() => setTheme(t.v)} className={cls("flex flex-col items-center gap-1.5 rounded-lg border p-3 text-[12px]", theme === t.v ? "border-accent bg-accent/10" : "border-line hover:border-accent/50")}>
                    <t.icon size={18} />{t.l}
                  </button>
                ))}
              </div>
              <div className="grid gap-2 sm:grid-cols-2">
                {([["guided", "Guided mode", "Plain-language labels, extra explanations, advanced tools hidden."], ["developer", "Developer mode", "Shows Automation and Tasks, denser information."]] as const).map(([v, l, d]) => (
                  <button key={v} onClick={() => setMode(v)} className={cls("rounded-lg border p-3 text-left", mode === v ? "border-accent bg-accent/10" : "border-line hover:border-accent/50")}>
                    <div className="text-[13px] font-medium">{l}</div><div className="text-xs text-muted">{d}</div>
                  </button>
                ))}
              </div>
            </div>
          </Panel>

          <Panel title="Git">
            <div className="space-y-2 p-3 text-[13px]">
              <div className="flex items-center justify-between"><span className="text-muted">Git</span><span>{env ? env.git ?? <span className="text-err">not found — install from git-scm.com</span> : <Spinner size={12} />}</span></div>
              <div className="flex items-center justify-between"><span className="text-muted">Git LFS</span><span>{env ? env.lfs ?? <span className="text-warn">not installed</span> : <Spinner size={12} />}</span></div>
              <div className="flex items-center justify-between">
                <span className="text-muted">Identity</span>
                <span className="flex items-center gap-2">{identity?.name ?? identity?.globalName ? `${identity?.name ?? identity?.globalName} <${identity?.email ?? identity?.globalEmail}>` : <span className="text-warn">not set</span>}
                  <Button size="sm" icon={UserCog} onClick={() => setIdentityOpen(true)}>Edit</Button></span>
              </div>
            </div>
          </Panel>

          <Panel title="Privacy & security">
            <div className="space-y-1.5 p-3 text-[12px] text-muted">
              <div className="flex gap-1.5"><CheckCircle2 size={13} className="mt-0.5 text-ok" />No telemetry or analytics. GitDrop only talks to GitHub and the notification endpoints you configure.</div>
              <div className="flex gap-1.5"><CheckCircle2 size={13} className="mt-0.5 text-ok" />Tokens and webhook secrets are stored in the operating system's credential vault, never in plain-text files.</div>
              <div className="flex gap-1.5"><CheckCircle2 size={13} className="mt-0.5 text-ok" />Commits are scanned for secrets; force-push and history rewriting are never performed.</div>
              <div className="flex gap-1.5"><CheckCircle2 size={13} className="mt-0.5 text-ok" />Repository scripts never run until you trust the workspace.</div>
              {info && <div className="pt-1">Local data: <span className="selectable font-mono">{info.dataDir}</span></div>}
            </div>
          </Panel>

          <Panel title="About">
            <div className="space-y-1 p-3 text-[13px]">
              <div>GitDrop {info?.version ?? ""} <span className="text-muted">({info?.os})</span></div>
              <div className="text-xs text-muted">by FoulFoxHacks · Licensed under the Apache License 2.0. “GitDrop” and the GitDrop logo are trademarks of FoulFoxHacks.</div>
              <div className="flex flex-wrap gap-2 pt-2">
                <Button size="sm" icon={ExternalLink} onClick={() => openUrl("https://github.com/foulfoxhacks/GitDrop-Repository-Manager")}>Source code</Button>
                <Button size="sm" icon={ExternalLink} onClick={() => openUrl("https://github.com/foulfoxhacks/GitDrop-Repository-Manager/issues")}>Report an issue</Button>
                <Button size="sm" icon={ExternalLink} onClick={() => openUrl("https://github.com/foulfoxhacks/GitDrop-Repository-Manager/security/advisories/new")}>Report a vulnerability</Button>
              </div>
            </div>
          </Panel>
        </div>
      </div>
      <IdentityDialog open={identityOpen} onClose={() => { setIdentityOpen(false); api.identity(root).then(setIdentity).catch(() => {}); }} root={root} />
      {device && <DeviceFlow onClose={() => { setDevice(false); refreshAccounts(); }} />}
    </div>
  );
}

function DeviceFlow({ onClose }: { onClose: () => void }) {
  const { toast } = useApp();
  const [privateRepos, setPrivateRepos] = useState(true);
  const [code, setCode] = useState<DeviceCode | null>(null);
  const [state, setState] = useState<"idle" | "waiting" | "done" | "error">("idle");
  const [error, setError] = useState<string | null>(null);
  const cancelled = useRef(false);
  useEffect(() => () => { cancelled.current = true; }, []);

  const start = async () => {
    setError(null);
    try {
      const c = await api.deviceStart(privateRepos);
      setCode(c);
      setState("waiting");
      await navigator.clipboard.writeText(c.user_code).catch(() => {});
      openUrl(c.verification_uri);
      let interval = c.interval;
      const deadline = Date.now() + c.expires_in * 1000;
      while (!cancelled.current && Date.now() < deadline) {
        await new Promise((r) => setTimeout(r, interval * 1000));
        if (cancelled.current) return;
        const r = await api.devicePoll(c.device_code);
        if (r.state === "done") { setState("done"); toast({ kind: "success", title: `Signed in as ${r.account?.login}` }); setTimeout(onClose, 900); return; }
        if (r.state === "slowDown" && r.interval) interval = r.interval;
        if (r.state === "denied" || r.state === "expired") throw r.state === "denied" ? "Access was denied in the browser." : "The code expired. Try again.";
      }
      if (!cancelled.current) throw "The code expired. Try again.";
    } catch (e) {
      setState("error");
      setError(errText(e));
    }
  };

  return (
    <Modal open onClose={onClose} title="Sign in to GitHub" footer={<Button onClick={onClose}>{state === "done" ? "Close" : "Cancel"}</Button>}>
      <div className="space-y-3 text-[13px]">
        {state === "idle" && (<>
          <p className="text-muted">GitDrop opens github.com in your browser. Enter the code shown here to authorize this computer. Your password is never seen by GitDrop.</p>
          <Checkbox checked={privateRepos} onChange={setPrivateRepos} label="Allow access to private repositories (repo scope)" />
          <Button variant="primary" icon={LogIn} onClick={start}>Get sign-in code</Button>
        </>)}
        {code && state === "waiting" && (
          <div className="space-y-3 text-center">
            <div className="text-muted">Enter this code at <button className="text-accent hover:underline" onClick={() => openUrl(code.verification_uri)}>{code.verification_uri}</button></div>
            <div className="selectable font-mono text-3xl font-bold tracking-[0.3em]">{code.user_code}</div>
            <Button size="sm" icon={ClipboardCopy} onClick={() => navigator.clipboard.writeText(code.user_code)}>Copy code</Button>
            <div className="flex items-center justify-center gap-2 text-xs text-muted"><Spinner size={12} />Waiting for authorization…</div>
          </div>
        )}
        {state === "done" && <div className="flex items-center gap-2 text-ok"><CheckCircle2 size={16} />Signed in.</div>}
        {state === "error" && (<><div className="rounded border border-err/40 bg-err/10 p-2 text-err">{error}</div><Button onClick={() => { setState("idle"); setCode(null); }}>Try again</Button></>)}
      </div>
    </Modal>
  );
}

export { Field };
