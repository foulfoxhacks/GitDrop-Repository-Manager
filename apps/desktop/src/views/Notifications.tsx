// SPDX-License-Identifier: Apache-2.0
// Notification rules (Discord, Telegram, signed webhooks, desktop) and delivery history.
import { useEffect, useState } from "react";
import { Bell, CheckCircle2, CircleAlert, Clock, Pencil, Plus, RotateCcw, Send, Trash2 } from "lucide-react";
import { api, errText } from "../api";
import { useApp } from "../store";
import { Badge, Button, Checkbox, Empty, ErrorBox, Field, Header, IconButton, Input, Modal, Select, Skeleton, Tabs, TextArea, confirmDialog } from "../components/ui";
import { ago, cls } from "../lib/format";
import type { DeliveryRecord, Destination, Prepared, Rule, RuleView, Trigger } from "../types";

const DEST_LABEL: Record<Destination["type"], string> = { discord: "Discord", telegram: "Telegram", webhook: "HTTPS webhook", desktop: "Desktop" };

function newRule(): Rule {
  const id = crypto.randomUUID();
  return {
    id, name: "", enabled: true, triggers: ["workflow.failed"], repos: [], branches: [], sources: [],
    destination: { type: "discord", urlSecret: `rule:${id}:url` }, template: null,
    retry: { maxAttempts: 4, baseDelayMs: 1000, maxDelayMs: 30000, timeoutMs: 10000 },
  };
}

function destFor(type: Destination["type"], id: string, prev: Destination): Destination {
  switch (type) {
    case "discord": return { type, urlSecret: `rule:${id}:url` };
    case "telegram": return { type, tokenSecret: `rule:${id}:token`, chatId: prev.type === "telegram" ? prev.chatId : "" };
    case "webhook": return { type, urlSecret: `rule:${id}:url`, signingSecret: prev.type === "webhook" ? prev.signingSecret : null };
    default: return { type: "desktop" };
  }
}

export default function Notifications() {
  const { run } = useApp();
  const [tab, setTab] = useState<"rules" | "deliveries">("rules");
  const [rules, setRules] = useState<RuleView[] | null>(null);
  const [triggers, setTriggers] = useState<Trigger[]>([]);
  const [deliveries, setDeliveries] = useState<DeliveryRecord[] | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [edit, setEdit] = useState<{ rule: Rule; secretsSet: string[] } | null>(null);

  const load = () => {
    setErr(null);
    api.rules().then(setRules).catch((e) => { setErr(errText(e)); setRules([]); });
    api.deliveries(200).then(setDeliveries).catch(() => setDeliveries([]));
  };
  useEffect(() => { load(); api.triggers().then(setTriggers).catch(() => {}); }, []);

  const test = async (r: Rule) => {
    const ok = await confirmDialog({ title: `Send a test notification via “${r.name}”?`, body: `A sample event is delivered to the configured ${DEST_LABEL[r.destination.type]} destination. This sends a real message.`, confirm: "Send test" });
    if (!ok) return;
    const d = await run("Sending test notification", () => api.testRule(r.id));
    if (d) run(d.status === "delivered" ? "Test delivered" : "Test notification", async () => { if (d.status !== "delivered") throw d.error || d.status; }, { success: d.status === "delivered" ? "Test notification delivered" : undefined });
    load();
  };

  return (
    <div className="flex h-full flex-col">
      <Header title="Notifications" subtitle="Send alerts to Discord, Telegram, webhooks or your desktop. Secrets are kept in the OS credential vault."
        actions={<Button size="sm" variant="primary" icon={Plus} onClick={() => setEdit({ rule: newRule(), secretsSet: [] })}>New rule</Button>} />
      <Tabs tabs={[{ id: "rules" as const, label: "Rules", count: rules?.length }, { id: "deliveries" as const, label: "Delivery history", count: deliveries?.length }]} value={tab} onChange={setTab} />
      {err && <ErrorBox error={err} onRetry={load} />}
      <div className="min-h-0 flex-1 overflow-auto">
        {tab === "rules" ? (
          rules === null ? <Skeleton /> : rules.length === 0 ? (
            <Empty icon={Bell} title="No notification rules" action={<Button variant="primary" icon={Plus} onClick={() => setEdit({ rule: newRule(), secretsSet: [] })}>Create a rule</Button>}>For example: tell a Discord channel when CI fails on main.</Empty>
          ) : rules.map(({ rule: r, secretsSet }) => (
            <div key={r.id} className="flex items-center gap-3 border-b border-line/50 px-4 py-2.5 text-[13px]">
              <input type="checkbox" aria-label="Enabled" checked={r.enabled} onChange={async (e) => { await run("Saving rule", () => api.saveRule({ ...r, enabled: e.target.checked }, {})); load(); }} />
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2 font-medium">{r.name}<Badge tone="accent">{DEST_LABEL[r.destination.type]}</Badge>{!r.enabled && <Badge>disabled</Badge>}</div>
                <div className="truncate text-xs text-muted">{r.triggers.join(", ")}{r.repos.length > 0 && ` · repos: ${r.repos.join(", ")}`}{r.branches.length > 0 && ` · branches: ${r.branches.join(", ")}`}</div>
              </div>
              <Button size="sm" icon={Send} onClick={() => test(r)}>Test</Button>
              <IconButton icon={Pencil} label="Edit" onClick={() => setEdit({ rule: structuredClone(r), secretsSet })} />
              <IconButton icon={Trash2} label="Delete" onClick={async () => {
                if (await confirmDialog({ title: `Delete rule “${r.name}”?`, body: "The rule and its stored secrets are removed from this computer.", confirm: "Delete", danger: true })) { await run("Deleting rule", () => api.deleteRule(r.id)); load(); }
              }} />
            </div>
          ))
        ) : deliveries === null ? <Skeleton /> : deliveries.length === 0 ? <Empty icon={Send} title="No deliveries yet" /> : deliveries.map((d) => (
          <div key={d.id} className="flex items-center gap-3 border-b border-line/50 px-4 py-2 text-[13px]">
            {d.status === "delivered" ? <CheckCircle2 size={14} className="text-ok" /> : d.status === "pending" ? <Clock size={14} className="text-warn" /> : <CircleAlert size={14} className="text-err" />}
            <div className="min-w-0 flex-1">
              <div className="truncate">{d.destination}</div>
              <div className="truncate text-xs text-muted">{d.status} · {d.attempts} attempt(s){d.responseCode ? ` · HTTP ${d.responseCode}` : ""}{d.error && ` · ${d.error}`} · {ago(d.ts)}</div>
            </div>
            {d.status !== "delivered" && <Button size="sm" icon={RotateCcw} onClick={() => run("Retrying delivery", () => api.retryDelivery(d.id), { success: "Retried" }).then(load)}>Retry</Button>}
          </div>
        ))}
      </div>
      {edit && <RuleEditor initial={edit.rule} secretsSet={edit.secretsSet} triggers={triggers} onClose={() => setEdit(null)} onSaved={() => { setEdit(null); load(); }} />}
    </div>
  );
}

function RuleEditor({ initial, secretsSet, triggers, onClose, onSaved }: { initial: Rule; secretsSet: string[]; triggers: Trigger[]; onClose: () => void; onSaved: () => void }) {
  const [r, setR] = useState<Rule>(initial);
  const [secrets, setSecrets] = useState<Record<string, string>>({});
  const [preview, setPreview] = useState<Prepared | null>(null);
  const [previewKind, setPreviewKind] = useState(initial.triggers[0] ?? "workflow.failed");
  const [error, setError] = useState<string | null>(null);
  const set = (p: Partial<Rule>) => setR((x) => ({ ...x, ...p }));
  const d = r.destination;
  const list = (s: string) => s.split(",").map((x) => x.trim()).filter(Boolean);
  const secretField = (key: string, label: string, placeholder: string, hint?: string) => (
    <Field label={label} hint={secretsSet.includes(key) ? "Stored securely. Leave blank to keep the current value." : hint}>
      <Input type="password" autoComplete="off" value={secrets[key] ?? ""} placeholder={secretsSet.includes(key) ? "••••••••  (unchanged)" : placeholder} onChange={(e) => setSecrets((s) => ({ ...s, [key]: e.target.value }))} />
    </Field>
  );
  const needs: string[] = d.type === "discord" || d.type === "webhook" ? [d.urlSecret] : d.type === "telegram" ? [d.tokenSecret] : [];
  const missing = needs.filter((k) => !secretsSet.includes(k) && !(secrets[k] ?? "").trim());
  const urlErr = (() => {
    const k = d.type === "discord" || d.type === "webhook" ? d.urlSecret : null;
    const v = k ? (secrets[k] ?? "").trim() : "";
    if (!v) return null;
    if (!v.startsWith("https://")) return "Must be an https:// URL";
    if (d.type === "discord" && !/^https:\/\/(discord|discordapp)\.com\/api\/webhooks\//.test(v)) return "Expected a Discord webhook URL (https://discord.com/api/webhooks/…)";
    return null;
  })();
  const save = async () => {
    setError(null);
    try {
      await api.saveRule(r, secrets);
      onSaved();
    } catch (e) {
      setError(errText(e));
    }
  };
  useEffect(() => {
    const t = setTimeout(() => api.previewRule(r, previewKind).then(setPreview).catch(() => setPreview(null)), 200);
    return () => clearTimeout(t);
  }, [r, previewKind]);
  return (
    <Modal open onClose={onClose} title={initial.name ? `Edit “${initial.name}”` : "New notification rule"} width={760}
      footer={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!r.name.trim() || r.triggers.length === 0 || missing.length > 0 || !!urlErr} title={missing.length ? "Enter the required secret" : undefined} onClick={save}>Save rule</Button></>}>
      <div className="grid gap-4 md:grid-cols-2">
        <div className="space-y-3">
          {error && <div className="rounded border border-err/40 bg-err/10 p-2 text-xs text-err">{error}</div>}
          <Field label="Name"><Input value={r.name} onChange={(e) => set({ name: e.target.value })} placeholder="CI failures to #dev" /></Field>
          <Field label="Destination">
            <Select className="w-full" value={d.type} onChange={(e) => set({ destination: destFor(e.target.value as Destination["type"], r.id, d) })}>
              {Object.entries(DEST_LABEL).map(([k, v]) => <option key={k} value={k}>{v}</option>)}
            </Select>
          </Field>
          {d.type === "discord" && secretField(d.urlSecret, "Discord webhook URL", "https://discord.com/api/webhooks/…", "Channel settings → Integrations → Webhooks.")}
          {urlErr && <div className="text-[11px] text-err">{urlErr}</div>}
          {d.type === "telegram" && (<>
            {secretField(d.tokenSecret, "Bot token", "123456:ABC…", "Create a bot with @BotFather.")}
            <Field label="Chat ID"><Input value={d.chatId} onChange={(e) => set({ destination: { ...d, chatId: e.target.value } })} placeholder="-1001234567890" /></Field>
          </>)}
          {d.type === "webhook" && (<>
            {secretField(d.urlSecret, "Endpoint URL", "https://example.com/hooks/gitdrop")}
            <Checkbox checked={!!d.signingSecret} onChange={(v) => set({ destination: { ...d, signingSecret: v ? `rule:${r.id}:signing` : null } })} label="Sign requests (X-GitDrop-Signature-256, HMAC-SHA256)" />
            {d.signingSecret && secretField(d.signingSecret, "Signing secret", "a long random string")}
          </>)}
          {d.type === "desktop" && <div className="text-xs text-muted">Shows a native desktop notification.</div>}
          <Field label="Repositories (comma separated, * wildcards; empty = all)"><Input value={r.repos.join(", ")} onChange={(e) => set({ repos: list(e.target.value) })} placeholder="GitDrop, my-*" /></Field>
          <Field label="Branches (empty = all)"><Input value={r.branches.join(", ")} onChange={(e) => set({ branches: list(e.target.value) })} placeholder="main, release/*" /></Field>
          <Field label="Sources">
            <div className="flex gap-3">{["local", "github", "automation"].map((s) => <Checkbox key={s} checked={r.sources.length === 0 || r.sources.includes(s)} onChange={(v) => {
              const all = ["local", "github", "automation"];
              const cur = r.sources.length === 0 ? all : r.sources;
              const next = v ? [...new Set([...cur, s])] : cur.filter((x) => x !== s);
              set({ sources: next.length === all.length ? [] : next });
            }} label={s} />)}</div>
          </Field>
        </div>
        <div className="space-y-3">
          <Field label="Triggers">
            <div className="grid max-h-56 grid-cols-1 gap-1 overflow-auto rounded border border-line p-2">
              {triggers.map((t) => <Checkbox key={t.id} checked={r.triggers.includes(t.id)} onChange={(v) => set({ triggers: v ? [...r.triggers, t.id] : r.triggers.filter((x) => x !== t.id) })} label={<span>{t.label} <span className="font-mono text-[10px] text-muted">{t.id}</span></span>} />)}
            </div>
          </Field>
          <Field label="Message template (optional)" hint="Variables: {{emoji}} {{title}} {{repo}} {{branch}} {{message}} {{status}} {{short_ref}} {{time}}">
            <TextArea rows={3} className="font-mono text-xs" value={r.template ?? ""} placeholder="{{emoji}} **{{title}}** — {{repo}}{{branch_suffix}}" onChange={(e) => set({ template: e.target.value || null })} />
          </Field>
          <div className="grid grid-cols-2 gap-2">
            <Field label="Max attempts"><Input type="number" min={1} max={10} value={r.retry.maxAttempts} onChange={(e) => set({ retry: { ...r.retry, maxAttempts: Math.max(1, Math.min(10, +e.target.value || 1)) } })} /></Field>
            <Field label="Timeout (s)"><Input type="number" min={1} max={60} value={r.retry.timeoutMs / 1000} onChange={(e) => set({ retry: { ...r.retry, timeoutMs: Math.max(1, Math.min(60, +e.target.value || 10)) * 1000 } })} /></Field>
          </div>
          <div>
            <div className="mb-1 flex items-center justify-between text-xs font-medium text-muted">Preview
              <Select className="h-6 text-[11px]" value={previewKind} onChange={(e) => setPreviewKind(e.target.value)}>{triggers.map((t) => <option key={t.id} value={t.id}>{t.label}</option>)}</Select>
            </div>
            <div className={cls("rounded border border-line bg-bg p-2 text-[12px]", !preview && "text-muted")}>
              {preview ? <><div className="selectable whitespace-pre-wrap">{preview.text}</div><div className="mt-1 truncate font-mono text-[10px] text-muted">→ {preview.displayUrl}</div></> : "Preview unavailable"}
            </div>
          </div>
        </div>
      </div>
    </Modal>
  );
}

