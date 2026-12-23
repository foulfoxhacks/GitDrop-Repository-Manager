// SPDX-License-Identifier: Apache-2.0
// Repository health report with one-click fixes.
import { useEffect, useState } from "react";
import { CheckCircle2, CircleAlert, HeartPulse, Info, RefreshCw, TriangleAlert, Wrench } from "lucide-react";
import { api, errText } from "../api";
import { useApp } from "../store";
import { Badge, Button, Empty, ErrorBox, Header, Modal, Panel, Select, Skeleton } from "../components/ui";
import { cls } from "../lib/format";
import type { Diagnostic, HealthReport } from "../types";

const LICENSES = [
  { v: "mit", l: "MIT" }, { v: "apache-2.0", l: "Apache 2.0" }, { v: "gpl-3.0", l: "GPL 3.0" }, { v: "bsd-3-clause", l: "BSD 3-Clause" },
  { v: "mpl-2.0", l: "Mozilla Public License 2.0" }, { v: "unlicense", l: "The Unlicense" },
];

export default function Health() {
  const { active, run, bump, setView, revision, setPendingPath } = useApp();
  const [report, setReport] = useState<HealthReport | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [license, setLicense] = useState<string | null>(null);
  const root = active?.repoRoot ?? active?.root ?? null;
  const load = () => { if (!root) return; setErr(null); setReport(null); api.health(root).then(setReport).catch((e) => setErr(errText(e))); };
  useEffect(load, [root, revision]);
  if (!root) return null;

  const fix = async (d: Diagnostic) => {
    if (!d.action) return;
    switch (d.action) {
      case "add-license": setLicense("mit"); return;
      case "publish": case "lfs": setView("publish"); return;
      case "set-identity": setView("settings"); return;
      case "open-changes": case "open-conflicts": setView("changes"); return;
      case "create-branch": case "fix-remote": setView("branches"); return;
      case "open-gitignore": setPendingPath(".gitignore"); setView("explorer"); return;
      case "init": await run("Initializing repository", () => api.init(root, "main"), { success: "Repository initialized" }); break;
      case "pull": await run("Pulling", () => api.pull(root, "fast-forward-only"), { success: "Pulled" }); break;
      case "push": {
        const s = await api.status(root);
        if (s.branch) await run("Pushing", () => api.push(root, s.upstream?.split("/")[0] ?? "origin", s.branch!, !s.upstream), { success: "Pushed" });
        break;
      }
      default: await run("Applying fix", () => api.healthFix(root, d.action!), { success: "Fixed" });
    }
    bump();
  };

  const score = report?.score ?? 0;
  const tone = score >= 85 ? "text-ok" : score >= 60 ? "text-warn" : "text-err";
  const grouped = (sev: Diagnostic["severity"]) => report?.diagnostics.filter((d) => d.severity === sev) ?? [];

  return (
    <div className="flex h-full flex-col">
      <Header title="Repository health" subtitle={active?.name} actions={<Button size="sm" icon={RefreshCw} onClick={load}>Re-check</Button>} />
      {err && <ErrorBox error={err} onRetry={load} />}
      <div className="min-h-0 flex-1 overflow-auto">
        {!report && !err ? <Skeleton rows={8} /> : report && (
          <div className="mx-auto max-w-3xl space-y-4 p-4">
            <div className="flex items-center gap-5 rounded-lg border border-line bg-surface p-5">
              <div className="relative h-24 w-24">
                <svg viewBox="0 0 36 36" className="h-24 w-24 -rotate-90">
                  <circle cx="18" cy="18" r="15.9" fill="none" stroke="var(--gd-surface2)" strokeWidth="3" />
                  <circle cx="18" cy="18" r="15.9" fill="none" stroke="currentColor" className={tone} strokeWidth="3" strokeDasharray={`${score} 100`} strokeLinecap="round" />
                </svg>
                <div className={cls("absolute inset-0 flex items-center justify-center text-2xl font-bold", tone)}>{score}</div>
              </div>
              <div>
                <div className="text-lg font-semibold">{score >= 85 ? "Looking healthy" : score >= 60 ? "A few things to tidy up" : "Needs attention"}</div>
                <div className="text-[13px] text-muted">{grouped("error").length} error(s) · {grouped("warning").length} warning(s) · {grouped("info").length} suggestion(s)</div>
                <div className="mt-1 flex flex-wrap gap-1">{report.project.labels.map((l) => <Badge key={l} tone="accent">{l}</Badge>)}</div>
              </div>
            </div>
            {report.diagnostics.length === 0 ? <Empty icon={HeartPulse} title="No issues found" /> : (["error", "warning", "info"] as const).map((sev) => grouped(sev).length > 0 && (
              <Panel key={sev} title={sev === "error" ? "Errors" : sev === "warning" ? "Warnings" : "Suggestions"}>
                {grouped(sev).map((d) => (
                  <div key={d.id} className="flex items-start gap-3 border-t border-line/50 px-3 py-2.5 first:border-0">
                    {sev === "error" ? <CircleAlert size={16} className="mt-0.5 shrink-0 text-err" /> : sev === "warning" ? <TriangleAlert size={16} className="mt-0.5 shrink-0 text-warn" /> : <Info size={16} className="mt-0.5 shrink-0 text-accent" />}
                    <div className="min-w-0 flex-1">
                      <div className="text-[13px] font-medium">{d.title}</div>
                      <div className="selectable whitespace-pre-wrap text-xs text-muted">{d.detail}</div>
                      {d.fix && !d.action && <div className="mt-1 text-xs"><span className="text-muted">How to fix:</span> {d.fix}</div>}
                    </div>
                    {d.action && <Button size="sm" icon={Wrench} onClick={() => fix(d)}>{d.fix || "Fix"}</Button>}
                  </div>
                ))}
              </Panel>
            ))}
            {report.diagnostics.length > 0 && report.diagnostics.every((d) => d.severity === "info") && <div className="flex items-center justify-center gap-1.5 text-[13px] text-ok"><CheckCircle2 size={14} />No errors or warnings.</div>}
          </div>
        )}
      </div>
      <Modal open={license !== null} onClose={() => setLicense(null)} title="Add a license" footer={<><Button onClick={() => setLicense(null)}>Cancel</Button><Button variant="primary" onClick={async () => { const l = license; setLicense(null); await run("Adding license", () => api.healthFix(root, "add-license", l), { success: "LICENSE added" }); bump(); }}>Add LICENSE</Button></>}>
        <div className="space-y-2 text-[13px]">
          <p className="text-muted">The license text is fetched from GitHub's license API with your name and the current year. Choose carefully — it defines how others may use your code.</p>
          <Select className="w-full" value={license ?? "mit"} onChange={(e) => setLicense(e.target.value)}>{LICENSES.map((l) => <option key={l.v} value={l.v}>{l.l}</option>)}</Select>
        </div>
      </Modal>
    </div>
  );
}
