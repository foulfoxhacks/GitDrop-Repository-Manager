// SPDX-License-Identifier: Apache-2.0
// Content widgets: virtualized list, diff viewer, Markdown, code editor and
// the command palette.
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import DOMPurify from "dompurify";
import { marked } from "marked";
import { Command, FileText, FolderOpen, Search } from "lucide-react";
import { parseDiff } from "../lib/diff";
import { cls } from "../lib/format";
import { useApp } from "../store";
import { NAV, pickFolder } from "./shell";
import { api } from "../api";
import type { SearchHit } from "../types";

/** Fixed-row-height virtualized list for large collections. */
export function VirtualList<T>({ items, rowHeight, render, className, overscan = 8 }: { items: T[]; rowHeight: number; render: (item: T, index: number) => ReactNode; className?: string; overscan?: number }) {
  const ref = useRef<HTMLDivElement>(null);
  const [scroll, setScroll] = useState(0);
  const [height, setHeight] = useState(600);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setHeight(el.clientHeight));
    ro.observe(el);
    setHeight(el.clientHeight);
    return () => ro.disconnect();
  }, []);
  const start = Math.max(0, Math.floor(scroll / rowHeight) - overscan);
  const end = Math.min(items.length, Math.ceil((scroll + height) / rowHeight) + overscan);
  return (
    <div ref={ref} className={cls("overflow-auto", className)} onScroll={(e) => setScroll(e.currentTarget.scrollTop)}>
      <div style={{ height: items.length * rowHeight, position: "relative" }}>
        <div style={{ transform: `translateY(${start * rowHeight}px)` }}>{items.slice(start, end).map((it, i) => render(it, start + i))}</div>
      </div>
    </div>
  );
}

export function DiffView({ diff, className }: { diff: string; className?: string }) {
  const lines = useMemo(() => parseDiff(diff), [diff]);
  if (!diff.trim()) return <div className="p-4 text-xs text-muted">No differences.</div>;
  if (/^Binary file/m.test(diff) || /Binary files .* differ/.test(diff)) return <div className="p-4 text-xs text-muted">Binary file — no text diff available.</div>;
  return (
    <div className={cls("selectable overflow-auto font-mono text-[12px] leading-[18px]", className)}>
      <table className="w-full border-collapse">
        <tbody>
          {lines.slice(0, 20000).map((l, i) =>
            l.kind === "meta" ? null : l.kind === "hunk" ? (
              <tr key={i} className="bg-accent/10 text-accent">
                <td colSpan={3} className="px-3 py-0.5">{l.text}</td>
              </tr>
            ) : (
              <tr key={i} className={l.kind === "add" ? "bg-ok/10" : l.kind === "del" ? "bg-err/10" : ""}>
                <td className="w-10 select-none border-r border-line/50 px-1.5 text-right text-muted/60">{l.oldNo ?? ""}</td>
                <td className="w-10 select-none border-r border-line/50 px-1.5 text-right text-muted/60">{l.newNo ?? ""}</td>
                <td className="whitespace-pre px-2">
                  <span className={cls("mr-2 select-none", l.kind === "add" ? "text-ok" : l.kind === "del" ? "text-err" : "text-muted/40")}>{l.kind === "add" ? "+" : l.kind === "del" ? "−" : " "}</span>
                  {l.text}
                </td>
              </tr>
            ),
          )}
        </tbody>
      </table>
    </div>
  );
}

/** Sanitized Markdown rendering (no scripts, no remote embeds). */
export function Markdown({ source, className }: { source: string; className?: string }) {
  const html = useMemo(() => {
    const raw = marked.parse(source, { async: false, gfm: true }) as string;
    return DOMPurify.sanitize(raw, { FORBID_TAGS: ["style", "iframe", "form", "object", "embed"], FORBID_ATTR: ["style"] });
  }, [source]);
  return <div className={cls("md selectable text-[13px] leading-relaxed", className)} dangerouslySetInnerHTML={{ __html: html }} />;
}

/** CodeMirror editor, loaded lazily so the shell starts fast. */
export function CodeEditor({ value, language, onChange, onSave, readOnly }: { value: string; language: string; onChange: (v: string) => void; onSave?: () => void; readOnly?: boolean }) {
  const host = useRef<HTMLDivElement>(null);
  const viewRef = useRef<any>(null);
  const cb = useRef({ onChange, onSave });
  cb.current = { onChange, onSave };
  useEffect(() => {
    let disposed = false;
    (async () => {
      const [{ EditorView, keymap, lineNumbers, highlightActiveLine, drawSelection }, { EditorState }, cmds, lang, search, ac] = await Promise.all([
        import("@codemirror/view"),
        import("@codemirror/state"),
        import("@codemirror/commands"),
        import("@codemirror/language"),
        import("@codemirror/search"),
        import("@codemirror/autocomplete"),
      ]);
      const langExt = await loadLanguage(language);
      if (disposed || !host.current) return;
      const theme = EditorView.theme({
        "&": { height: "100%", fontSize: "12.5px", backgroundColor: "var(--gd-bg)", color: "var(--gd-fg)" },
        ".cm-content": { fontFamily: "var(--font-mono)", caretColor: "var(--gd-accent)" },
        ".cm-gutters": { backgroundColor: "var(--gd-bg)", color: "var(--gd-muted)", border: "none" },
        ".cm-activeLine": { backgroundColor: "color-mix(in srgb, var(--gd-surface2) 60%, transparent)" },
        ".cm-activeLineGutter": { backgroundColor: "transparent", color: "var(--gd-fg)" },
        "&.cm-focused .cm-selectionBackground, .cm-selectionBackground": { backgroundColor: "color-mix(in srgb, var(--gd-accent) 30%, transparent) !important" },
        ".cm-panels": { backgroundColor: "var(--gd-surface)", color: "var(--gd-fg)" },
        ".cm-searchMatch": { backgroundColor: "color-mix(in srgb, var(--gd-warn) 35%, transparent)" },
      });
      const save = keymap.of([{ key: "Mod-s", preventDefault: true, run: () => { cb.current.onSave?.(); return true; } }]);
      const state = EditorState.create({
        doc: value,
        extensions: [
          lineNumbers(), highlightActiveLine(), drawSelection(), cmds.history(), lang.indentOnInput(), lang.bracketMatching(), ac.closeBrackets(),
          lang.syntaxHighlighting(lang.defaultHighlightStyle, { fallback: true }), search.highlightSelectionMatches(),
          save, keymap.of([...cmds.defaultKeymap, ...cmds.historyKeymap, ...search.searchKeymap, cmds.indentWithTab]),
          theme, EditorState.readOnly.of(!!readOnly), EditorView.lineWrapping,
          EditorView.updateListener.of((u) => { if (u.docChanged) cb.current.onChange(u.state.doc.toString()); }),
          ...(langExt ? [langExt] : []),
        ],
      });
      viewRef.current = new EditorView({ state, parent: host.current });
    })();
    return () => {
      disposed = true;
      viewRef.current?.destroy();
      viewRef.current = null;
    };
  }, [language, readOnly]);
  // External value changes (e.g. reload) replace the document.
  useEffect(() => {
    const v = viewRef.current;
    if (v && v.state.doc.toString() !== value) v.dispatch({ changes: { from: 0, to: v.state.doc.length, insert: value } });
  }, [value]);
  return <div ref={host} className="h-full min-h-0 overflow-hidden" />;
}

async function loadLanguage(l: string): Promise<any> {
  switch (l) {
    case "typescript": return (await import("@codemirror/lang-javascript")).javascript({ typescript: true, jsx: true });
    case "javascript": return (await import("@codemirror/lang-javascript")).javascript({ jsx: true });
    case "json": return (await import("@codemirror/lang-json")).json();
    case "markdown": return (await import("@codemirror/lang-markdown")).markdown();
    case "rust": return (await import("@codemirror/lang-rust")).rust();
    case "python": return (await import("@codemirror/lang-python")).python();
    case "css": return (await import("@codemirror/lang-css")).css();
    case "html": return (await import("@codemirror/lang-html")).html();
    case "yaml": return (await import("@codemirror/lang-yaml")).yaml();
    default: return null;
  }
}

interface PaletteItem { id: string; label: string; hint?: string; icon: typeof Command; run: () => void }

export function CommandPalette() {
  const app = useApp();
  const { paletteOpen, setPaletteOpen, setView, root, openWorkspace, setPendingPath, bump } = app;
  const [q, setQ] = useState("");
  const [sel, setSel] = useState(0);
  const [files, setFiles] = useState<SearchHit[]>([]);
  useEffect(() => { if (paletteOpen) { setQ(""); setSel(0); setFiles([]); } }, [paletteOpen]);
  useEffect(() => {
    if (!paletteOpen || !root || q.trim().length < 2) { setFiles([]); return; }
    const t = setTimeout(() => api.search(root, "", q.trim(), false, ).then((h) => setFiles(h.slice(0, 30))).catch(() => setFiles([])), 150);
    return () => clearTimeout(t);
  }, [q, root, paletteOpen]);
  const commands: PaletteItem[] = [
    ...NAV.map((n) => ({ id: `nav:${n.id}`, label: `Go to ${n.label}`, hint: n.key ? `Ctrl+${n.key}` : undefined, icon: n.icon, run: () => setView(n.id) })),
    { id: "open", label: "Open folder…", hint: "Ctrl+O", icon: FolderOpen, run: async () => { const p = await pickFolder(); if (p) openWorkspace(p); } },
    { id: "settings", label: "Open settings", hint: "Ctrl+,", icon: Command, run: () => setView("settings") },
    { id: "refresh", label: "Refresh repository", hint: "F5", icon: Command, run: () => bump() },
    { id: "theme", label: "Toggle light / dark theme", icon: Command, run: () => app.setTheme(app.theme === "light" ? "dark" : "light") },
    { id: "mode", label: `Switch to ${app.mode === "guided" ? "Developer" : "Guided"} mode`, icon: Command, run: () => app.setMode(app.mode === "guided" ? "developer" : "guided") },
  ];
  const ql = q.toLowerCase();
  const items: PaletteItem[] = [
    ...commands.filter((c) => c.label.toLowerCase().includes(ql)),
    ...files.map((f) => ({ id: `file:${f.path}`, label: f.path, hint: "file", icon: FileText, run: () => { setPendingPath(f.path); setView("explorer"); } })),
  ];
  if (!paletteOpen) return null;
  const go = (i: number) => { const it = items[i]; if (it) { setPaletteOpen(false); it.run(); } };
  return (
    <div className="fixed inset-0 z-50 flex justify-center bg-black/40 pt-24" onMouseDown={(e) => e.target === e.currentTarget && setPaletteOpen(false)}>
      <div className="h-fit w-[560px] max-w-[92vw] overflow-hidden rounded-xl border border-line bg-surface shadow-2xl" role="dialog" aria-label="Command palette">
        <div className="flex items-center gap-2 border-b border-line px-3">
          <Search size={15} className="text-muted" />
          <input
            autoFocus
            className="h-11 flex-1 bg-transparent text-[14px] outline-none placeholder:text-muted"
            placeholder={root ? "Type a command or file name…" : "Type a command…"}
            value={q}
            onChange={(e) => { setQ(e.target.value); setSel(0); }}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown") { e.preventDefault(); setSel((s) => Math.min(s + 1, items.length - 1)); }
              else if (e.key === "ArrowUp") { e.preventDefault(); setSel((s) => Math.max(s - 1, 0)); }
              else if (e.key === "Enter") go(sel);
              else if (e.key === "Escape") setPaletteOpen(false);
            }}
          />
        </div>
        <div className="max-h-96 overflow-auto py-1">
          {items.length === 0 && <div className="p-4 text-center text-xs text-muted">No matches</div>}
          {items.map((it, i) => (
            <button key={it.id} onMouseEnter={() => setSel(i)} onClick={() => go(i)} className={cls("flex w-full items-center gap-2.5 px-3 py-1.5 text-left text-[13px]", i === sel && "bg-accent/15")}>
              <it.icon size={14} className="text-muted" />
              <span className="flex-1 truncate">{it.label}</span>
              {it.hint && <span className="text-[11px] text-muted">{it.hint}</span>}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}
