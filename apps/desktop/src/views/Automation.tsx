// SPDX-License-Identifier: Apache-2.0
// Visual automation workflows: trigger → steps with success/failure branches.
import { useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { ArrowDown, Ban, CheckCircle2, CircleAlert, Copy, Download, FileUp, Loader2, Play, Plus, Save, ShieldAlert, ShieldCheck, Trash2, Workflow as WorkflowIcon } from "lucide-react";
import { api, errText } from "../api";
import { useApp } from "../store";
import { Badge, Button, Checkbox, Empty, ErrorBox, Field, Header, IconButton, Input, Panel, Select, Skeleton, Tabs, confirmDialog } from "../components/ui";
import { ago, cls } from "../lib/format";
import type { Execution, RuleView, Trigger, WfNode, Workflow } from "../types";

const KINDS: { v: string; l: string }[] = [
  { v: "action", l: "Action" }, { v: "condition", l: "Condition" }, { v: "delay", l: "Delay" }, { v: "notify", l: "Notify" }, { v: "approval", l: "Approval" },
];
const ACTIONS = [
  { v: "runTask", l: "Run a project task (requires approval)" }, { v: "gitFetch", l: "Fetch from remotes" }, { v: "gitPull", l: "Pull (fast-forward only)" },
  { v: "gitPush", l: "Push current branch" }, { v: "createTag", l: "Create a tag" }, { v: "healthCheck", l: "Fail if health check reports errors" }, { v: "log", l: "Write to the execution log" },
];
const FIELDS = ["kind", "repo", "branch", "status", "source", "message", "previous"];
const OPS = [{ v: "eq", l: "equals" }, { v: "neq", l: "does not equal" }, { v: "contains", l: "contains" }, { v: "startsWith", l: "starts with" }, { v: "glob", l: "matches glob" }];

function blankWorkflow(): Workflow {
  return {
    schema: "gitdrop.workflow/v1", id: crypto.randomUUID(), name: "New workflow", enabled: false, trusted: false,
    trigger: { kinds: ["push.completed"], repos: [], branches: [] }, start: "step1",
    nodes: [{ id: "step1", kind: "action", label: "Fetch", config: { action: "gitFetch" }, next: null, onFailure: null, retries: 0, x: 0, y: 0 }],
    timeoutMs: 600000, maxSteps: 50,
  };
}

export default function Automation() {
  const { run, root, toast } = useApp();
  const [tab, setTab] = useState<"workflows" | "runs">("workflows");
  const [list, setList] = useState<Workflow[] | null>(null);
  const [execs, setExecs] = useState<Execution[]>([]);
  const [sel, setSel] = useState<Workflow | null>(null);
  const [dirty, setDirty] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [triggers, setTriggers] = useState<Trigger[]>([]);
  const [rules, setRules] = useState<RuleView[]>([]);
  const [running, setRunning] = useState<string[]>([]);

  const load = () => {
    setErr(null);
    api.workflows().then(setList).catch((e) => { setErr(errText(e)); setList([]); });
    api.executions().then(setExecs).catch(() => {});
  };
  useEffect(() => { load(); api.triggers().then(setTriggers).catch(() => {}); api.rules().then(setRules).catch(() => {}); }, []);
  useEffect(() => {
    const a = listen<{ key: string; workflow: string }>("automation://started", (e) => setRunning((r) => [...r, e.payload.key]));
    const b = listen<Execution>("automation://finished", (e) => { setRunning((r) => r.slice(1)); load(); toast({ kind: e.payload.status === "success" ? "success" : "error", title: `Automation “${e.payload.workflowName}” ${e.payload.status}`, detail: e.payload.error || undefined }); });
    return () => { a.then((f) => f()); b.then((f) => f()); };
  }, []);

  const select = async (w: Workflow | null) => {
    if (dirty && !(await confirmDialog({ title: "Discard unsaved changes?", body: "The selected workflow has unsaved edits.", confirm: "Discard", danger: true }))) return;
    setSel(w ? structuredClone(w) : null);
    setDirty(false);
  };
  const update = (w: Workflow) => { setSel(w); setDirty(true); };
  const save = async () => {
    if (!sel) return;
    const r = await run("Saving workflow", () => api.saveWorkflow(sel), { success: "Workflow saved" });
    if (r !== undefined) { setDirty(false); load(); }
  };

  return (
    <div className="flex h-full flex-col">
      <Header title="Automation" subtitle="Run steps automatically when events happen. Workflows never run shell commands — tasks need trust and approval."
        actions={<>
          <Button size="sm" icon={FileUp} onClick={async () => {
            const f = await openDialog({ multiple: false, filters: [{ name: "GitDrop workflow", extensions: ["json"] }] });
            if (typeof f !== "string") return;
            const text = await fetchLocal(f);
            if (text === null) return;
            const w = await run("Importing workflow", () => api.importWorkflow(text), { success: "Imported (disabled and untrusted until you review it)" });
            if (w) { load(); select(w); }
          }}>Import</Button>
          <Button size="sm" icon={Copy} onClick={async () => { const w = await api.exampleWorkflow(); w.id = crypto.randomUUID(); w.enabled = false; w.trusted = false; select(w); setDirty(true); }}>From example</Button>
          <Button size="sm" variant="primary" icon={Plus} onClick={() => { select(blankWorkflow()); setDirty(true); }}>New workflow</Button>
        </>} />
      <Tabs tabs={[{ id: "workflows" as const, label: "Workflows", count: list?.length }, { id: "runs" as const, label: "Run history", count: execs.length }]} value={tab} onChange={setTab} />
      {err && <ErrorBox error={err} onRetry={load} />}
      {tab === "runs" ? <Runs execs={execs} /> : (
        <div className="flex min-h-0 flex-1">
          <div className="w-72 shrink-0 overflow-auto border-r border-line">
            {list === null ? <Skeleton /> : list.length === 0 ? <Empty icon={WorkflowIcon} title="No workflows">Start from the example or create one.</Empty> : list.map((w) => (
              <button key={w.id} onClick={() => select(w)} className={cls("block w-full border-b border-line/50 px-3 py-2 text-left text-[13px]", sel?.id === w.id ? "bg-accent/15" : "hover:bg-surface2")}>
                <div className="flex items-center gap-1.5 font-medium">{w.name}{w.trusted ? <ShieldCheck size={12} className="text-ok" /> : <ShieldAlert size={12} className="text-warn" />}</div>
                <div className="truncate text-xs text-muted">{w.enabled ? "enabled" : "disabled"} · on {w.trigger.kinds.join(", ") || "manual"} · {w.nodes.length} step(s)</div>
              </button>
            ))}
          </div>
          <div className="min-w-0 flex-1 overflow-auto">
            {sel ? (
              <Editor w={sel} onChange={update} dirty={dirty} triggers={triggers} rules={rules}
                onSave={save}
                onRun={async () => {
                  if (!root) { toast({ kind: "warning", title: "Open a workspace to run workflows against" }); return; }
                  if (dirty) { toast({ kind: "warning", title: "Save the workflow first" }); return; }
                  if (await confirmDialog({ title: `Run “${sel.name}” now?`, body: `Runs against ${root}. Steps that change the repository or need approval will ask first.`, confirm: "Run" })) run("Running workflow", () => api.runWorkflow(sel.id, root)).then(load);
                }}
                onCancel={() => run("Cancelling", () => api.cancelWorkflows(null), { success: "Cancellation requested" })}
                running={running.length > 0}
                onDelete={async () => {
                  if (await confirmDialog({ title: `Delete “${sel.name}”?`, body: "This removes the workflow. Run history is kept.", confirm: "Delete", danger: true })) { await run("Deleting", () => api.deleteWorkflow(sel.id)); setSel(null); setDirty(false); load(); }
                }}
                onExport={async () => {
                  const json = dirty ? JSON.stringify(sel, null, 2) : await api.exportWorkflow(sel.id).catch(() => JSON.stringify(sel, null, 2));
                  const p = await saveDialog({ defaultPath: `${sel.name.replace(/[^\w-]+/g, "-")}.gitdrop-workflow.json`, filters: [{ name: "JSON", extensions: ["json"] }] });
                  if (p) { const dir = p.replace(/[\\/][^\\/]+$/, ""); await run("Exporting workflow", () => api.writeText(dir, p.slice(dir.length + 1), json, null), { success: "Workflow exported" }); }
                }}
              />
            ) : <Empty icon={WorkflowIcon} title="Select or create a workflow" />}
          </div>
        </div>
      )}
    </div>
  );
}

function Editor({ w, onChange, dirty, triggers, rules, onSave, onRun, onCancel, running, onDelete, onExport }: {
  w: Workflow; onChange: (w: Workflow) => void; dirty: boolean; triggers: Trigger[]; rules: RuleView[];
  onSave: () => void; onRun: () => void; onCancel: () => void; running: boolean; onDelete: () => void; onExport: () => void;
}) {
  const set = (p: Partial<Workflow>) => onChange({ ...w, ...p });
  const setNode = (id: string, p: Partial<WfNode>) => set({ nodes: w.nodes.map((n) => (n.id === id ? { ...n, ...p } : n)) });
  const ids = w.nodes.map((n) => n.id);
  const order = useMemo(() => {
    // Display order: walk success chain from start, then the rest.
    const seen = new Set<string>();
    const out: WfNode[] = [];
    let cur: string | null = w.start;
    while (cur && !seen.has(cur)) { const n = w.nodes.find((x) => x.id === cur); if (!n) break; seen.add(cur); out.push(n); cur = n.next; }
    w.nodes.forEach((n) => { if (!seen.has(n.id)) out.push(n); });
    return out;
  }, [w]);
  const addNode = () => {
    let i = w.nodes.length + 1;
    while (ids.includes(`step${i}`)) i++;
    const id = `step${i}`;
    const last = order.filter((n) => n.next === null).pop();
    const node: WfNode = { id, kind: "action", label: "Log", config: { action: "log", message: "Hello from GitDrop" }, next: null, onFailure: null, retries: 0, x: 0, y: 0 };
    set({ nodes: [...w.nodes.map((n) => (last && n.id === last.id ? { ...n, next: id } : n)), node] });
  };
  const removeNode = (id: string) => {
    if (w.nodes.length === 1) return;
    const nodes = w.nodes.filter((n) => n.id !== id).map((n) => ({ ...n, next: n.next === id ? w.nodes.find((x) => x.id === id)?.next ?? null : n.next, onFailure: n.onFailure === id ? null : n.onFailure }));
    set({ nodes, start: w.start === id ? nodes[0].id : w.start });
  };
  const usesTask = w.nodes.some((n) => n.kind === "action" && n.config.action === "runTask");
  return (
    <div className="space-y-4 p-4">
      <div className="flex flex-wrap items-center gap-2">
        <Input className="h-9 max-w-sm text-[15px] font-semibold" value={w.name} onChange={(e) => set({ name: e.target.value })} />
        {dirty && <Badge tone="warn">unsaved</Badge>}
        <div className="flex-1" />
        <Button size="sm" variant="primary" icon={Save} disabled={!dirty} onClick={onSave}>Save</Button>
        {running ? <Button size="sm" variant="danger" icon={Ban} onClick={onCancel}>Cancel runs</Button> : <Button size="sm" icon={Play} onClick={onRun}>Run now</Button>}
        <IconButton icon={Download} label="Export JSON" onClick={onExport} />
        <IconButton icon={Trash2} label="Delete workflow" onClick={onDelete} />
      </div>
      <div className="grid gap-4 lg:grid-cols-2">
        <Panel title="Trigger">
          <div className="space-y-3 p-3">
            <Checkbox checked={w.enabled} onChange={(v) => set({ enabled: v })} label="Enabled — run automatically when a matching event happens" />
            <div className="grid max-h-40 grid-cols-1 gap-1 overflow-auto rounded border border-line p-2">
              {triggers.map((t) => <Checkbox key={t.id} checked={w.trigger.kinds.includes(t.id)} onChange={(v) => set({ trigger: { ...w.trigger, kinds: v ? [...w.trigger.kinds, t.id] : w.trigger.kinds.filter((k) => k !== t.id) } })} label={t.label} />)}
            </div>
            <div className="grid grid-cols-2 gap-2">
              <Field label="Repositories (empty = all)"><Input value={w.trigger.repos.join(", ")} onChange={(e) => set({ trigger: { ...w.trigger, repos: splitList(e.target.value) } })} /></Field>
              <Field label="Branches (empty = all)"><Input value={w.trigger.branches.join(", ")} onChange={(e) => set({ trigger: { ...w.trigger, branches: splitList(e.target.value) } })} /></Field>
            </div>
          </div>
        </Panel>
        <Panel title="Safety">
          <div className="space-y-3 p-3 text-[12px]">
            <div className={cls("flex items-start gap-2 rounded border p-2", w.trusted ? "border-ok/40 bg-ok/10" : "border-warn/40 bg-warn/10")}>
              {w.trusted ? <ShieldCheck size={15} className="mt-0.5 text-ok" /> : <ShieldAlert size={15} className="mt-0.5 text-warn" />}
              <div className="flex-1">
                <div className="font-medium">{w.trusted ? "Trusted" : "Not trusted"}</div>
                <div className="text-muted">{w.trusted ? "This workflow may run project tasks (each run still asks for approval)." : "Untrusted workflows cannot run project tasks. Imported workflows always start untrusted."}</div>
              </div>
              <Button size="sm" onClick={async () => {
                if (!w.trusted && !(await confirmDialog({ title: "Trust this workflow?", body: <div>Trusted workflows can run project tasks such as <span className="font-mono">npm run build</span>, which execute code from the repository. Only trust workflows you wrote or reviewed.{usesTask && <p className="mt-2 text-warn">This workflow uses “Run a project task”.</p>}</div>, confirm: "Trust workflow" }))) return;
                set({ trusted: !w.trusted });
              }}>{w.trusted ? "Revoke" : "Trust"}</Button>
            </div>
            <div className="grid grid-cols-2 gap-2">
              <Field label="Timeout (minutes)"><Input type="number" min={1} max={120} value={Math.round(w.timeoutMs / 60000)} onChange={(e) => set({ timeoutMs: Math.max(1, Math.min(120, +e.target.value || 10)) * 60000 })} /></Field>
              <Field label="Max steps per run"><Input type="number" min={1} max={200} value={w.maxSteps} onChange={(e) => set({ maxSteps: Math.max(1, Math.min(200, +e.target.value || 50)) })} /></Field>
            </div>
          </div>
        </Panel>
      </div>
      <Panel title="Steps" actions={<Button size="sm" icon={Plus} onClick={addNode}>Add step</Button>}>
        <div className="space-y-1 p-3">
          {order.map((n, i) => (
            <div key={n.id}>
              <NodeCard n={n} ids={ids} isStart={w.start === n.id} rules={rules} onChange={(p) => setNode(n.id, p)} onRemove={() => removeNode(n.id)} onStart={() => set({ start: n.id })} />
              {i < order.length - 1 && n.next === order[i + 1].id && <div className="flex justify-center py-0.5 text-muted"><ArrowDown size={14} /></div>}
              {i < order.length - 1 && n.next !== order[i + 1].id && <div className="h-3" />}
            </div>
          ))}
        </div>
      </Panel>
    </div>
  );
}

function NodeCard({ n, ids, isStart, rules, onChange, onRemove, onStart }: { n: WfNode; ids: string[]; isStart: boolean; rules: RuleView[]; onChange: (p: Partial<WfNode>) => void; onRemove: () => void; onStart: () => void }) {
  const cfg = (p: Record<string, unknown>) => onChange({ config: { ...n.config, ...p } });
  const others = ids.filter((x) => x !== n.id);
  return (
    <div className={cls("rounded-lg border bg-bg p-3", isStart ? "border-accent/60" : "border-line")}>
      <div className="flex flex-wrap items-center gap-2">
        <span className="font-mono text-[11px] text-muted">{n.id}</span>
        {isStart ? <Badge tone="accent">start</Badge> : <button className="text-[11px] text-muted hover:text-fg" onClick={onStart}>make start</button>}
        <Select className="h-7 text-xs" value={n.kind} onChange={(e) => onChange({ kind: e.target.value, config: defaultConfig(e.target.value) })}>{KINDS.map((k) => <option key={k.v} value={k.v}>{k.l}</option>)}</Select>
        <Input className="h-7 max-w-64 flex-1" value={n.label} placeholder="Label" onChange={(e) => onChange({ label: e.target.value })} />
        <div className="flex-1" />
        <IconButton icon={Trash2} label="Remove step" onClick={onRemove} disabled={ids.length === 1} />
      </div>
      <div className="mt-2 grid gap-2 sm:grid-cols-3">
        {n.kind === "action" && (<>
          <Select className="sm:col-span-2" value={n.config.action ?? ""} onChange={(e) => onChange({ config: { action: e.target.value } })}>{ACTIONS.map((a) => <option key={a.v} value={a.v}>{a.l}</option>)}</Select>
          {n.config.action === "runTask" && <Input placeholder="Task id (e.g. npm:build)" value={n.config.taskId ?? ""} onChange={(e) => cfg({ taskId: e.target.value })} />}
          {n.config.action === "createTag" && <Input placeholder="Tag name, e.g. auto-{{short_ref}}" value={n.config.name ?? ""} onChange={(e) => cfg({ name: e.target.value })} />}
          {n.config.action === "log" && <Input placeholder="Message" value={n.config.message ?? ""} onChange={(e) => cfg({ message: e.target.value })} />}
        </>)}
        {n.kind === "condition" && (<>
          <Select value={n.config.field ?? "branch"} onChange={(e) => cfg({ field: e.target.value })}>{FIELDS.map((f) => <option key={f}>{f}</option>)}</Select>
          <Select value={n.config.op ?? "eq"} onChange={(e) => cfg({ op: e.target.value })}>{OPS.map((o) => <option key={o.v} value={o.v}>{o.l}</option>)}</Select>
          <Input value={n.config.value ?? ""} placeholder="value" onChange={(e) => cfg({ value: e.target.value })} />
        </>)}
        {n.kind === "delay" && <Field label="Wait (seconds, max 3600)"><Input type="number" min={0} max={3600} value={(n.config.ms ?? 0) / 1000} onChange={(e) => cfg({ ms: Math.max(0, Math.min(3600, +e.target.value || 0)) * 1000 })} /></Field>}
        {n.kind === "notify" && (
          <Select className="sm:col-span-2" value={n.config.ruleId ?? ""} onChange={(e) => cfg({ ruleId: e.target.value })}>
            <option value="">Choose a notification rule…</option>
            {rules.map((r) => <option key={r.rule.id} value={r.rule.id}>{r.rule.name}</option>)}
          </Select>
        )}
        {n.kind === "approval" && <Input className="sm:col-span-3" placeholder="Question to ask" value={n.config.prompt ?? ""} onChange={(e) => cfg({ prompt: e.target.value })} />}
      </div>
      <div className="mt-2 flex flex-wrap items-center gap-3 text-[12px] text-muted">
        <label className="flex items-center gap-1">{n.kind === "condition" ? "If true →" : "On success →"}
          <Select className="h-7 text-xs" value={n.next ?? ""} onChange={(e) => onChange({ next: e.target.value || null })}><option value="">end</option>{others.map((x) => <option key={x}>{x}</option>)}</Select>
        </label>
        <label className="flex items-center gap-1">{n.kind === "condition" ? "If false →" : "On failure →"}
          <Select className="h-7 text-xs" value={n.onFailure ?? ""} onChange={(e) => onChange({ onFailure: e.target.value || null })}><option value="">stop</option>{others.map((x) => <option key={x}>{x}</option>)}</Select>
        </label>
        {(n.kind === "action" || n.kind === "notify") && (
          <label className="flex items-center gap-1">Retries
            <Select className="h-7 text-xs" value={n.retries} onChange={(e) => onChange({ retries: +e.target.value })}>{[0, 1, 2, 3].map((r) => <option key={r}>{r}</option>)}</Select>
          </label>
        )}
      </div>
    </div>
  );
}

function Runs({ execs }: { execs: Execution[] }) {
  const [open, setOpen] = useState<string | null>(null);
  if (execs.length === 0) return <Empty icon={WorkflowIcon} title="No runs yet" />;
  return (
    <div className="min-h-0 flex-1 overflow-auto">
      {execs.map((e) => (
        <div key={e.id} className="border-b border-line/50">
          <button className="flex w-full items-center gap-2 px-4 py-2 text-left text-[13px] hover:bg-surface2" onClick={() => setOpen(open === e.id ? null : e.id)}>
            {e.status === "success" ? <CheckCircle2 size={14} className="text-ok" /> : e.status === "running" ? <Loader2 size={14} className="animate-spin text-warn" /> : <CircleAlert size={14} className="text-err" />}
            <span className="flex-1 truncate font-medium">{e.workflowName}</span>
            <span className="text-xs text-muted">{e.status} · {e.steps.length} step(s) · {((e.ended - e.started) / 1000).toFixed(1)}s · {ago(e.started)}</span>
          </button>
          {open === e.id && (
            <div className="space-y-1 px-10 pb-3 text-[12px]">
              {e.error && <div className="text-err">{e.error}</div>}
              {e.steps.map((s, i) => (
                <div key={i} className="flex gap-2">
                  <span className={cls("w-16 shrink-0", s.status === "success" ? "text-ok" : s.status === "skipped" ? "text-muted" : "text-err")}>{s.status}</span>
                  <span className="w-40 shrink-0 truncate">{s.label || s.nodeId}</span>
                  <span className="selectable min-w-0 flex-1 whitespace-pre-wrap text-muted">{s.output}{s.attempts > 1 && ` (${s.attempts} attempts)`}</span>
                </div>
              ))}
            </div>
          )}
        </div>
      ))}
    </div>
  );
}

function defaultConfig(kind: string): Record<string, unknown> {
  switch (kind) {
    case "action": return { action: "log", message: "" };
    case "condition": return { field: "branch", op: "eq", value: "main" };
    case "delay": return { ms: 5000 };
    case "notify": return { ruleId: "" };
    case "approval": return { prompt: "Continue?" };
    default: return {};
  }
}
const splitList = (s: string) => s.split(",").map((x) => x.trim()).filter(Boolean);

async function fetchLocal(path: string): Promise<string | null> {
  // Read via the workspace-free text reader: the parent folder acts as root.
  const dir = path.replace(/[\\/][^\\/]+$/, "");
  const name = path.slice(dir.length + 1);
  try {
    const c = await api.readText(dir, name);
    return c.content;
  } catch (e) {
    alert(errText(e));
    return null;
  }
}
