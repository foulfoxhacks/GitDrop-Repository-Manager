// SPDX-License-Identifier: Apache-2.0
// Project tasks (npm scripts, cargo, custom) with live output. Running code
// from a repository requires the user to trust that workspace first.
import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Ban, Hammer, Pencil, Play, Plus, ShieldAlert, ShieldCheck, Terminal, Trash2 } from "lucide-react";
import { api, errText } from "../api";
import { useApp } from "../store";
import { Badge, Button, Empty, ErrorBox, Field, Header, IconButton, Input, Modal, Skeleton, confirmDialog } from "../components/ui";
import { cls, stripAnsi } from "../lib/format";
import type { Task, TasksView } from "../types";

interface RunState { runId: string; task: Task; lines: { s: string; t: string }[]; code?: number | null; duration?: number; cancelled?: boolean }

export default function Tasks() {
  const { root, active, run } = useApp();
  const [view, setView] = useState<TasksView | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [runs, setRuns] = useState<RunState[]>([]);
  const [current, setCurrent] = useState<string | null>(null);
  const [edit, setEdit] = useState<Task | null>(null);
  const outRef = useRef<HTMLPreElement>(null);
  const wsRoot = active?.root ?? null;

  const load = () => { if (!wsRoot) return; setErr(null); api.tasks(wsRoot).then(setView).catch((e) => { setErr(errText(e)); setView({ trusted: false, detected: [], custom: [] }); }); };
  useEffect(load, [wsRoot]);
  useEffect(() => {
    const a = listen<{ runId: string; stream: string; line: string }>("task://output", (e) => {
      setRuns((rs) => rs.map((r) => (r.runId === e.payload.runId ? { ...r, lines: [...r.lines.slice(-5000), { s: e.payload.stream, t: e.payload.line }] } : r)));
    });
    const b = listen<{ runId: string; code: number | null; durationMs: number; cancelled: boolean }>("task://exit", (e) => {
      setRuns((rs) => rs.map((r) => (r.runId === e.payload.runId ? { ...r, code: e.payload.code, duration: e.payload.durationMs, cancelled: e.payload.cancelled } : r)));
    });
    return () => { a.then((f) => f()); b.then((f) => f()); };
  }, []);
  useEffect(() => { outRef.current?.scrollTo(0, outRef.current.scrollHeight); }, [runs, current]);

  if (!wsRoot) return null;
  const all = [...(view?.detected ?? []), ...(view?.custom ?? [])];

  const start = async (t: Task) => {
    const id = await run(`Starting ${t.label}`, () => api.runTask(wsRoot, t.id));
    if (id) { setRuns((r) => [{ runId: id, task: t, lines: [] }, ...r.slice(0, 19)]); setCurrent(id); }
  };
  const trust = async (v: boolean) => {
    if (v && !(await confirmDialog({ title: `Trust ${active?.name}?`, body: <div>Tasks run code from this repository (for example <span className="font-mono">package.json</span> scripts or <span className="font-mono">build.rs</span>) with your user permissions. Only trust projects you wrote or reviewed.</div>, confirm: "Trust this workspace" }))) return;
    await run("Saving trust", () => api.trustTasks(wsRoot, v));
    load();
  };
  const cur = runs.find((r) => r.runId === current);

  return (
    <div className="flex h-full flex-col">
      <Header title="Tasks" subtitle={root ? undefined : active?.name}
        actions={view && <>
          {view.trusted ? <Button size="sm" icon={ShieldCheck} onClick={() => trust(false)}>Trusted · revoke</Button> : <Button size="sm" variant="primary" icon={ShieldAlert} onClick={() => trust(true)}>Trust workspace</Button>}
          <Button size="sm" icon={Plus} onClick={() => setEdit({ id: `custom:${Date.now()}`, label: "", program: "", args: [], group: "custom" })}>Custom task</Button>
        </>} />
      {err && <ErrorBox error={err} onRetry={load} />}
      {view && !view.trusted && (
        <div className="flex items-center gap-2 border-b border-warn/40 bg-warn/10 px-4 py-2 text-[13px] text-warn"><ShieldAlert size={15} />Tasks are disabled until you trust this workspace. GitDrop never runs repository scripts automatically.</div>
      )}
      <div className="flex min-h-0 flex-1">
        <div className="w-80 shrink-0 overflow-auto border-r border-line">
          {view === null ? <Skeleton /> : all.length === 0 ? <Empty icon={Hammer} title="No tasks detected">Add a custom task, or add scripts to package.json / a Cargo.toml.</Empty> : (
            ["test", "build", "run", "lint", "custom", "other"].map((g) => {
              const ts = all.filter((t) => (t.group || "other") === g || (g === "other" && !["test", "build", "run", "lint", "custom"].includes(t.group)));
              if (!ts.length) return null;
              return (
                <div key={g}>
                  <div className="px-3 pb-1 pt-3 text-[10px] font-semibold uppercase tracking-wider text-muted">{g}</div>
                  {ts.map((t) => (
                    <div key={t.id} className="group flex items-center gap-2 px-3 py-1.5 text-[13px] hover:bg-surface2">
                      <div className="min-w-0 flex-1"><div className="truncate">{t.label}</div><div className="truncate font-mono text-[11px] text-muted">{t.program} {t.args.join(" ")}</div></div>
                      {t.group === "custom" && <IconButton icon={Pencil} label="Edit" onClick={() => setEdit(t)} />}
                      <IconButton icon={Play} label={view.trusted ? "Run" : "Trust the workspace to run tasks"} disabled={!view.trusted} onClick={() => start(t)} />
                    </div>
                  ))}
                </div>
              );
            })
          )}
        </div>
        <div className="flex min-w-0 flex-1 flex-col">
          {runs.length > 0 && (
            <div className="flex gap-1 overflow-x-auto border-b border-line px-2 py-1">
              {runs.map((r) => (
                <button key={r.runId} onClick={() => setCurrent(r.runId)} className={cls("flex shrink-0 items-center gap-1.5 rounded px-2 py-1 text-[12px]", current === r.runId ? "bg-surface2" : "hover:bg-surface2/60")}>
                  <span className={cls("h-2 w-2 rounded-full", r.code === undefined ? "animate-pulse bg-warn" : r.code === 0 ? "bg-ok" : "bg-err")} />{r.task.label}
                </button>
              ))}
            </div>
          )}
          {cur ? (
            <>
              <div className="flex items-center gap-2 border-b border-line px-3 py-1.5 text-[12px]">
                <span className="font-mono">{cur.task.program} {cur.task.args.join(" ")}</span>
                {cur.code === undefined ? <Badge tone="warn">running</Badge> : cur.cancelled ? <Badge>cancelled</Badge> : <Badge tone={cur.code === 0 ? "ok" : "err"}>exit {cur.code ?? "?"} · {((cur.duration ?? 0) / 1000).toFixed(1)}s</Badge>}
                <div className="flex-1" />
                {cur.code === undefined && <Button size="sm" variant="danger" icon={Ban} onClick={() => run("Stopping task", () => api.cancelTask(cur.runId))}>Stop</Button>}
                <Button size="sm" variant="ghost" onClick={() => navigator.clipboard.writeText(cur.lines.map((l) => stripAnsi(l.t)).join("\n"))}>Copy output</Button>
              </div>
              <pre ref={outRef} className="selectable min-h-0 flex-1 overflow-auto bg-bg p-3 font-mono text-[12px] leading-[18px]">
                {cur.lines.map((l, i) => <div key={i} className={l.s === "stderr" ? "text-warn" : ""}>{stripAnsi(l.t)}</div>)}
              </pre>
            </>
          ) : <Empty icon={Terminal} title="No task running">Run a task to see its live output here. Output is redacted for secrets.</Empty>}
        </div>
      </div>
      {edit && <CustomTaskDialog task={edit} existing={view?.custom ?? []} onClose={() => setEdit(null)} onSaved={() => { setEdit(null); load(); }} root={wsRoot} />}
    </div>
  );
}

function CustomTaskDialog({ task, existing, onClose, onSaved, root }: { task: Task; existing: Task[]; onClose: () => void; onSaved: () => void; root: string }) {
  const { run } = useApp();
  const [label, setLabel] = useState(task.label);
  const [program, setProgram] = useState(task.program);
  const [args, setArgs] = useState(task.args.join(" "));
  const isNew = !existing.some((t) => t.id === task.id);
  const save = async (remove = false) => {
    const t: Task = { ...task, label: label.trim(), program: program.trim(), args: splitArgs(args) };
    const list = remove ? existing.filter((x) => x.id !== task.id) : isNew ? [...existing, t] : existing.map((x) => (x.id === task.id ? t : x));
    const r = await run("Saving tasks", () => api.saveCustomTasks(root, list));
    if (r !== undefined) onSaved();
  };
  return (
    <Modal open onClose={onClose} title={isNew ? "New custom task" : "Edit custom task"} footer={<>
      {!isNew && <Button variant="danger" icon={Trash2} onClick={() => save(true)}>Delete</Button>}
      <div className="flex-1" /><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!label.trim() || !program.trim()} onClick={() => save()}>Save</Button>
    </>}>
      <div className="space-y-3">
        <Field label="Label"><Input value={label} onChange={(e) => setLabel(e.target.value)} placeholder="Build docs" /></Field>
        <Field label="Program" hint="An executable on PATH. Not run through a shell — pipes and && are not interpreted."><Input value={program} onChange={(e) => setProgram(e.target.value)} placeholder="npm" /></Field>
        <Field label="Arguments" hint='Space separated; use "quotes" for arguments with spaces.'><Input value={args} onChange={(e) => setArgs(e.target.value)} placeholder="run docs" /></Field>
      </div>
    </Modal>
  );
}

function splitArgs(s: string): string[] {
  const out: string[] = [];
  const re = /"([^"]*)"|(\S+)/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(s))) out.push(m[1] ?? m[2]);
  return out;
}
