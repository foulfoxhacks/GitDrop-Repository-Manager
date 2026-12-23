// SPDX-License-Identifier: Apache-2.0
// Repository-aware file explorer with inspector, previews and editor.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  ArrowDownUp, ChevronRight, ClipboardCopy, Copy, Eye, EyeOff, File, FileCode2, FileImage, FileJson, FilePlus, FileText, Folder, FolderOpen,
  FolderPlus, GitCommitHorizontal, History, LayoutGrid, List, Pencil, RefreshCw, Save, Scissors, Search, ExternalLink, Trash2, Undo2, X, ClipboardPaste,
} from "lucide-react";
import { api, errText } from "../api";
import { useApp } from "../store";
import { Badge, Button, ContextMenu, Empty, ErrorBox, IconButton, Input, Select, Skeleton, Tabs, confirmDialog, promptDialog, type MenuItem } from "../components/ui";
import { CodeEditor, Markdown, VirtualList } from "../components/widgets";
import { IMAGE_EXT, ago, bytes, cls, fullDate, languageFor, parentPath } from "../lib/format";
import type { Entry, FileContent, FileGitInfo, SearchHit, StatusEntry } from "../types";

type SortKey = "name" | "type" | "size" | "modified";
type GitFilter = "all" | "changed" | "staged" | "untracked";

function iconFor(e: Entry) {
  if (e.isDir) return Folder;
  if (IMAGE_EXT.has(e.ext)) return FileImage;
  if (e.ext === "json") return FileJson;
  if (["md", "txt"].includes(e.ext)) return FileText;
  if (["ts", "tsx", "js", "rs", "py", "cs", "css", "html", "toml", "yml", "yaml", "sh", "go", "c", "cpp", "h"].includes(e.ext)) return FileCode2;
  return File;
}

function statusLetter(s: StatusEntry | undefined): { t: string; tone: string } | null {
  if (!s) return null;
  if (s.conflicted) return { t: "C", tone: "text-err" };
  if (s.untracked) return { t: "U", tone: "text-ok" };
  const c = s.worktree !== "." ? s.worktree : s.index;
  const tone = c === "D" ? "text-err" : c === "A" ? "text-ok" : "text-warn";
  return { t: c, tone };
}

export default function Explorer() {
  const app = useApp();
  const { active, status, run, bump, revision, pendingPath, setPendingPath, toast } = app;
  const root = active!.root;
  const repoRoot = active!.repoRoot;
  const [dir, setDir] = useState("");
  const [entries, setEntries] = useState<Entry[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<string[]>([]);
  const [anchor, setAnchor] = useState<string | null>(null);
  const [focus, setFocus] = useState<Entry | null>(null);
  const [showHidden, setShowHidden] = useState(false);
  const [layout, setLayout] = useState<"list" | "grid">("list");
  const [sort, setSort] = useState<{ key: SortKey; asc: boolean }>({ key: "name", asc: true });
  const [gitFilter, setGitFilter] = useState<GitFilter>("all");
  const [extFilter, setExtFilter] = useState("");
  const [query, setQuery] = useState("");
  const [searchContents, setSearchContents] = useState(false);
  const [hits, setHits] = useState<SearchHit[] | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const [clip, setClip] = useState<{ paths: string[]; cut: boolean } | null>(null);
  const [dragOver, setDragOver] = useState<string | null>(null);
  const listRef = useRef<HTMLDivElement>(null);

  // Workspace-relative path → repo-relative path for status lookups.
  const prefix = useMemo(() => {
    if (!repoRoot || repoRoot === root) return "";
    const r = root.replace(/\\/g, "/");
    const rr = repoRoot.replace(/\\/g, "/");
    return r.startsWith(rr) ? r.slice(rr.length + 1) : "";
  }, [root, repoRoot]);
  const statusMap = useMemo(() => {
    const m = new Map<string, StatusEntry>();
    status?.entries.forEach((e) => m.set(e.path, e));
    return m;
  }, [status]);
  const repoPath = (p: string) => (prefix ? `${prefix}/${p}` : p);
  const dirHasChanges = (p: string) => {
    const rp = repoPath(p) + "/";
    for (const k of statusMap.keys()) if (k.startsWith(rp)) return true;
    return false;
  };

  const load = useCallback(async () => {
    setError(null);
    try {
      setEntries(await api.list(root, dir, showHidden));
    } catch (e) {
      setError(errText(e));
      setEntries([]);
    }
  }, [root, dir, showHidden]);
  useEffect(() => { load(); }, [load, revision]);

  // Jump to a file chosen in the command palette.
  useEffect(() => {
    if (!pendingPath) return;
    const p = pendingPath;
    setPendingPath(null);
    setDir(parentPath(p));
    api.stat(root, p).then((e) => { setFocus(e); setSelected([p]); }).catch(() => {});
  }, [pendingPath]);

  // Search (debounced).
  useEffect(() => {
    if (!query.trim()) { setHits(null); return; }
    const t = setTimeout(() => api.search(root, dir, query.trim(), searchContents).then(setHits).catch((e) => setError(errText(e))), 250);
    return () => clearTimeout(t);
  }, [query, searchContents, dir, root, revision]);

  // OS drag & drop into the current folder.
  useEffect(() => {
    (window as any).__gitdropExplorerDrop = true;
    const un = getCurrentWebview().onDragDropEvent(async (e) => {
      if (e.payload.type !== "drop" || !e.payload.paths.length) return;
      const paths = e.payload.paths;
      const ok = await confirmDialog({ title: "Copy into this folder?", body: <div>Copy {paths.length} item(s) into <span className="font-mono">/{dir}</span>? Existing files are never overwritten — duplicates get a “copy” suffix.</div>, confirm: "Copy here" });
      if (!ok) return;
      await run("Importing files", () => api.importFiles(root, paths, dir), { success: "Files copied" });
      bump();
    });
    return () => { (window as any).__gitdropExplorerDrop = false; un.then((f) => f()); };
  }, [root, dir]);

  const exts = useMemo(() => [...new Set((entries ?? []).filter((e) => !e.isDir && e.ext).map((e) => e.ext))].sort(), [entries]);

  const visible = useMemo(() => {
    let list = [...(entries ?? [])];
    if (extFilter) list = list.filter((e) => e.isDir || e.ext === extFilter);
    if (gitFilter !== "all") {
      list = list.filter((e) => {
        if (e.isDir) return dirHasChanges(e.path);
        const s = statusMap.get(repoPath(e.path));
        if (!s) return false;
        return gitFilter === "changed" ? true : gitFilter === "staged" ? s.staged : s.untracked;
      });
    }
    const dirMul = sort.asc ? 1 : -1;
    list.sort((a, b) => {
      if (a.isDir !== b.isDir) return a.isDir ? -1 : 1;
      let c = 0;
      if (sort.key === "name") c = a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: "base" });
      if (sort.key === "type") c = a.ext.localeCompare(b.ext) || a.name.localeCompare(b.name);
      if (sort.key === "size") c = a.size - b.size;
      if (sort.key === "modified") c = a.modified - b.modified;
      return c * dirMul;
    });
    return list;
  }, [entries, sort, gitFilter, extFilter, statusMap]);

  const openEntry = (e: Entry) => {
    if (e.isDir) { setDir(e.path); setSelected([]); setFocus(null); setQuery(""); }
    else setFocus(e);
  };

  const clickRow = (ev: React.MouseEvent, e: Entry) => {
    if (ev.shiftKey && anchor) {
      const idx = visible.findIndex((x) => x.path === anchor);
      const j = visible.findIndex((x) => x.path === e.path);
      const [a, b] = idx < j ? [idx, j] : [j, idx];
      setSelected(visible.slice(a, b + 1).map((x) => x.path));
    } else if (ev.ctrlKey || ev.metaKey) {
      setSelected((s) => (s.includes(e.path) ? s.filter((x) => x !== e.path) : [...s, e.path]));
      setAnchor(e.path);
    } else {
      setSelected([e.path]);
      setAnchor(e.path);
      if (!e.isDir) setFocus(e);
    }
  };

  const newItem = async (kind: "file" | "dir") => {
    const name = await promptDialog({ title: kind === "file" ? "New file" : "New folder", label: "Name", validate: (v) => (/[\\/:*?"<>|]/.test(v) ? "Name contains invalid characters" : null) });
    if (!name) return;
    const r = await run(`Creating ${name}`, () => (kind === "file" ? api.createFile(root, dir, name) : api.createDir(root, dir, name)));
    if (r) { bump(); if (kind === "file") setFocus(r); }
  };

  const renameItem = async (p: string) => {
    const cur = p.slice(p.lastIndexOf("/") + 1);
    const name = await promptDialog({ title: "Rename", label: "New name", initial: cur, confirm: "Rename" });
    if (!name || name === cur) return;
    const r = await run("Renaming", () => api.rename(root, p, name));
    if (r) { bump(); if (focus?.path === p) setFocus(r); setSelected([r.path]); }
  };

  const trashItems = async (paths: string[]) => {
    if (!paths.length) return;
    const ok = await confirmDialog({
      title: `Move ${paths.length} item(s) to the Recycle Bin?`,
      body: <div><ul className="max-h-40 overflow-auto font-mono text-xs">{paths.slice(0, 20).map((p) => <li key={p}>{p}</li>)}</ul><p className="mt-2 text-xs text-muted">You can restore them from the Recycle Bin. Unity .meta files move with their assets.</p></div>,
      confirm: "Move to Recycle Bin",
      danger: true,
    });
    if (!ok) return;
    await run("Deleting", () => api.trash(root, paths), { success: `Moved ${paths.length} item(s) to the Recycle Bin` });
    setSelected([]);
    if (focus && paths.includes(focus.path)) setFocus(null);
    bump();
  };

  const paste = async () => {
    if (!clip) return;
    const fn = clip.cut ? api.move : api.copy;
    const r = await run(clip.cut ? "Moving" : "Copying", () => fn(root, clip.paths, dir), { success: clip.cut ? "Moved" : "Copied" });
    if (r && clip.cut) setClip(null);
    bump();
  };

  const copyText = async (t: string, what: string) => {
    await navigator.clipboard.writeText(t);
    toast({ kind: "info", title: `${what} copied` });
  };

  const rowMenu = (ev: React.MouseEvent, e: Entry | null) => {
    ev.preventDefault();
    let sel = selected;
    if (e && !selected.includes(e.path)) { sel = [e.path]; setSelected(sel); }
    const items: MenuItem[] = e
      ? [
          { label: e.isDir ? "Open folder" : "Open preview", icon: e.isDir ? FolderOpen : Eye, onClick: () => openEntry(e) },
          ...(!e.isDir ? [{ label: "Open with default app", icon: ExternalLink, onClick: () => run("Opening", () => api.openExternal(root, e.path)) }] : []),
          { label: "Reveal in file manager", icon: FolderOpen, onClick: () => run("Revealing", () => api.reveal(root, e.path)) },
          { separator: true, label: "" },
          { label: "Copy absolute path", icon: ClipboardCopy, onClick: async () => copyText(await api.absPath(root, e.path), "Path") },
          { label: "Copy relative path", icon: ClipboardCopy, onClick: () => copyText(e.path, "Relative path") },
          { separator: true, label: "" },
          { label: "Cut", icon: Scissors, shortcut: "Ctrl+X", onClick: () => setClip({ paths: sel, cut: true }) },
          { label: "Copy", icon: Copy, shortcut: "Ctrl+C", onClick: () => setClip({ paths: sel, cut: false }) },
          { label: "Paste here", icon: ClipboardPaste, shortcut: "Ctrl+V", disabled: !clip && "Nothing to paste", onClick: paste },
          { label: "Rename", icon: Pencil, shortcut: "F2", disabled: sel.length !== 1 && "Select one item", onClick: () => renameItem(e.path) },
          ...(active?.isRepo ? [{ label: "Stage", icon: GitCommitHorizontal, onClick: () => run("Staging", () => api.stage(repoRoot!, sel.map(repoPath))).then(bump) }] : []),
          { separator: true, label: "" },
          { label: "Move to Recycle Bin", icon: Trash2, danger: true, shortcut: "Del", onClick: () => trashItems(sel) },
        ]
      : [
          { label: "New file", icon: FilePlus, onClick: () => newItem("file") },
          { label: "New folder", icon: FolderPlus, onClick: () => newItem("dir") },
          { label: "Paste", icon: ClipboardPaste, disabled: !clip && "Nothing to paste", onClick: paste },
          { label: "Refresh", icon: RefreshCw, onClick: bump },
          { label: "Reveal folder", icon: FolderOpen, onClick: () => run("Revealing", () => api.reveal(root, dir)) },
        ];
    setMenu({ x: ev.clientX, y: ev.clientY, items });
  };

  const onKey = (ev: React.KeyboardEvent) => {
    if ((ev.target as HTMLElement).tagName === "INPUT") return;
    const mod = ev.ctrlKey || ev.metaKey;
    if (ev.key === "Delete") trashItems(selected);
    else if (ev.key === "F2" && selected.length === 1) renameItem(selected[0]);
    else if (mod && ev.key === "a") { ev.preventDefault(); setSelected(visible.map((v) => v.path)); }
    else if (mod && ev.key === "c" && selected.length) setClip({ paths: selected, cut: false });
    else if (mod && ev.key === "x" && selected.length) setClip({ paths: selected, cut: true });
    else if (mod && ev.key === "v") paste();
    else if (ev.key === "Backspace" && dir) setDir(parentPath(dir));
    else if (ev.key === "Enter" && selected.length === 1) { const e = visible.find((v) => v.path === selected[0]); if (e) openEntry(e); }
  };

  const onDrop = async (target: string, ev: React.DragEvent) => {
    ev.preventDefault();
    setDragOver(null);
    const data = ev.dataTransfer.getData("application/x-gitdrop-paths");
    if (!data) return;
    const paths: string[] = JSON.parse(data);
    if (paths.includes(target)) return;
    await run("Moving", () => api.move(root, paths, target), { success: `Moved ${paths.length} item(s)` });
    bump();
  };

  const crumbs = dir ? dir.split("/") : [];
  const row = (e: Entry) => {
    const s = e.isDir ? null : statusLetter(statusMap.get(repoPath(e.path)));
    const Icon = iconFor(e);
    const sel = selected.includes(e.path);
    return (
      <div
        key={e.path}
        role="row"
        aria-selected={sel}
        draggable
        onDragStart={(d) => { const ps = sel ? selected : [e.path]; d.dataTransfer.setData("application/x-gitdrop-paths", JSON.stringify(ps)); d.dataTransfer.effectAllowed = "move"; }}
        onDragOver={(d) => { if (e.isDir) { d.preventDefault(); setDragOver(e.path); } }}
        onDragLeave={() => setDragOver(null)}
        onDrop={(d) => e.isDir && onDrop(e.path, d)}
        onClick={(ev) => clickRow(ev, e)}
        onDoubleClick={() => openEntry(e)}
        onContextMenu={(ev) => rowMenu(ev, e)}
        className={cls(
          "grid h-7 cursor-default grid-cols-[1fr_90px_110px_24px] items-center gap-2 px-3 text-[13px]",
          sel ? "bg-accent/20" : "hover:bg-surface2",
          dragOver === e.path && "outline outline-1 outline-accent",
          clip?.cut && clip.paths.includes(e.path) && "opacity-50",
        )}
      >
        <div className="flex min-w-0 items-center gap-2">
          <Icon size={15} className={e.isDir ? "shrink-0 text-accent" : "shrink-0 text-muted"} />
          <span className={cls("truncate", e.hidden && "text-muted")}>{e.name}</span>
          {e.isSymlink && <Badge>link</Badge>}
          {e.isDir && dirHasChanges(e.path) && <span className="h-1.5 w-1.5 rounded-full bg-warn" />}
        </div>
        <span className="text-right text-xs text-muted">{e.isDir ? "" : bytes(e.size)}</span>
        <span className="truncate text-xs text-muted" title={fullDate(e.modified)}>{ago(e.modified)}</span>
        <span className={cls("text-center font-mono text-xs font-bold", s?.tone)}>{s?.t}</span>
      </div>
    );
  };

  return (
    <div className="flex h-full min-w-0" onKeyDown={onKey} tabIndex={-1}>
      <div className="flex min-w-0 flex-1 flex-col">
        {/* Toolbar */}
        <div className="flex flex-wrap items-center gap-1 border-b border-line px-2 py-1.5">
          <nav aria-label="Breadcrumb" className="flex min-w-0 flex-1 items-center gap-0.5 overflow-hidden text-[13px]">
            <button className="shrink-0 rounded px-1.5 py-0.5 font-medium hover:bg-surface2" onClick={() => setDir("")} onDragOver={(d) => d.preventDefault()} onDrop={(d) => onDrop("", d)}>{active!.name}</button>
            {crumbs.map((c, i) => {
              const p = crumbs.slice(0, i + 1).join("/");
              return (
                <span key={p} className="flex min-w-0 items-center">
                  <ChevronRight size={13} className="shrink-0 text-muted" />
                  <button className="truncate rounded px-1.5 py-0.5 hover:bg-surface2" onClick={() => setDir(p)} onDragOver={(d) => d.preventDefault()} onDrop={(d) => onDrop(p, d)}>{c}</button>
                </span>
              );
            })}
          </nav>
          <IconButton icon={FilePlus} label="New file" onClick={() => newItem("file")} />
          <IconButton icon={FolderPlus} label="New folder" onClick={() => newItem("dir")} />
          <IconButton icon={ClipboardPaste} label="Paste" disabled={!clip} onClick={paste} />
          <IconButton icon={RefreshCw} label="Refresh (F5)" onClick={bump} />
          <IconButton icon={showHidden ? Eye : EyeOff} label={showHidden ? "Hide hidden files" : "Show hidden files"} active={showHidden} onClick={() => setShowHidden(!showHidden)} />
          <IconButton icon={layout === "list" ? LayoutGrid : List} label={layout === "list" ? "Grid view" : "List view"} onClick={() => setLayout(layout === "list" ? "grid" : "list")} />
        </div>
        <div className="flex flex-wrap items-center gap-1.5 border-b border-line px-2 py-1.5">
          <div className="relative min-w-40 flex-1">
            <Search size={13} className="absolute left-2 top-2.5 text-muted" />
            <Input className="h-7 pl-7" placeholder={searchContents ? "Search file contents…" : "Search file names…"} value={query} onChange={(e) => setQuery(e.target.value)} />
          </div>
          <label className="flex items-center gap-1 text-xs text-muted"><input type="checkbox" checked={searchContents} onChange={(e) => setSearchContents(e.target.checked)} /> contents</label>
          <Select className="h-7 text-xs" value={extFilter} onChange={(e) => setExtFilter(e.target.value)} aria-label="Filter by extension">
            <option value="">All types</option>
            {exts.map((x) => <option key={x} value={x}>.{x}</option>)}
          </Select>
          {active!.isRepo && (
            <Select className="h-7 text-xs" value={gitFilter} onChange={(e) => setGitFilter(e.target.value as GitFilter)} aria-label="Filter by Git state">
              <option value="all">All files</option>
              <option value="changed">Changed</option>
              <option value="staged">Staged</option>
              <option value="untracked">Untracked</option>
            </Select>
          )}
          <Select className="h-7 text-xs" value={sort.key} onChange={(e) => setSort({ ...sort, key: e.target.value as SortKey })} aria-label="Sort by">
            <option value="name">Name</option>
            <option value="type">Type</option>
            <option value="size">Size</option>
            <option value="modified">Modified</option>
          </Select>
          <IconButton icon={ArrowDownUp} label={sort.asc ? "Ascending" : "Descending"} onClick={() => setSort({ ...sort, asc: !sort.asc })} />
        </div>
        {/* Listing */}
        <div ref={listRef} className="min-h-0 flex-1" onContextMenu={(ev) => { if (ev.target === ev.currentTarget || (ev.target as HTMLElement).dataset.empty) rowMenu(ev, null); }}>
          {error && <ErrorBox error={error} onRetry={load} />}
          {hits ? (
            <div className="h-full overflow-auto">
              <div className="px-3 py-1.5 text-xs text-muted">{hits.length} result(s){hits.length >= 500 ? " (limit reached)" : ""}</div>
              {hits.map((h, i) => (
                <button key={i} className="flex w-full items-center gap-2 px-3 py-1 text-left text-[13px] hover:bg-surface2" onClick={() => { setDir(parentPath(h.path)); setQuery(""); api.stat(root, h.path).then((e) => { if (e.isDir) setDir(e.path); else { setFocus(e); setSelected([e.path]); } }); }}>
                  <FileText size={14} className="shrink-0 text-muted" />
                  <span className="truncate font-mono text-xs">{h.path}{h.line ? `:${h.line}` : ""}</span>
                  {h.line > 0 && <span className="truncate text-xs text-muted">{h.text}</span>}
                </button>
              ))}
            </div>
          ) : entries === null ? (
            <Skeleton rows={12} />
          ) : visible.length === 0 ? (
            <div data-empty="1" className="h-full" onContextMenu={(ev) => rowMenu(ev, null)}>
              <Empty icon={FolderOpen} title={entries.length ? "No files match the filters" : "This folder is empty"}>Right-click to create a file or folder, or drop files here.</Empty>
            </div>
          ) : layout === "list" ? (
            <div className="flex h-full flex-col">
              <div className="grid grid-cols-[1fr_90px_110px_24px] gap-2 border-b border-line px-3 py-1 text-[11px] font-medium uppercase tracking-wide text-muted">
                <span>Name</span><span className="text-right">Size</span><span>Modified</span><span />
              </div>
              {dir && (
                <div className="flex h-7 cursor-default items-center gap-2 px-3 text-[13px] text-muted hover:bg-surface2" onDoubleClick={() => setDir(parentPath(dir))} onDragOver={(d) => d.preventDefault()} onDrop={(d) => onDrop(parentPath(dir), d)}>
                  <Undo2 size={14} /> ..
                </div>
              )}
              <VirtualList className="min-h-0 flex-1" items={visible} rowHeight={28} render={(e) => row(e)} />
            </div>
          ) : (
            <div className="grid h-full grid-cols-[repeat(auto-fill,minmax(110px,1fr))] content-start gap-2 overflow-auto p-3" data-empty="1">
              {visible.map((e) => {
                const Icon = iconFor(e);
                return (
                  <button key={e.path} onClick={(ev) => clickRow(ev, e)} onDoubleClick={() => openEntry(e)} onContextMenu={(ev) => rowMenu(ev, e)}
                    className={cls("flex flex-col items-center gap-1.5 rounded-lg border p-3 text-center", selected.includes(e.path) ? "border-accent bg-accent/15" : "border-transparent hover:bg-surface2")}>
                    <Icon size={30} className={e.isDir ? "text-accent" : "text-muted"} />
                    <span className="line-clamp-2 break-all text-xs">{e.name}</span>
                  </button>
                );
              })}
            </div>
          )}
        </div>
        <div className="border-t border-line px-3 py-1 text-[11px] text-muted">
          {visible.length} item(s){selected.length > 0 && ` · ${selected.length} selected`}{clip && ` · ${clip.paths.length} on clipboard (${clip.cut ? "cut" : "copy"})`}
        </div>
      </div>
      <div className="flex w-[44%] min-w-80 max-w-[720px] flex-col border-l border-line bg-sidebar/40">
        {focus ? <FilePane key={focus.path} entry={focus} onClose={() => setFocus(null)} repoPath={repoPath(focus.path)} onRenamed={(e) => setFocus(e)} /> : (
          <Empty icon={Eye} title="Nothing selected">Select a file to preview it, inspect its Git history or edit it.</Empty>
        )}
      </div>
      {menu && <ContextMenu {...menu} onClose={() => setMenu(null)} />}
    </div>
  );
}

function FilePane({ entry, onClose, repoPath }: { entry: Entry; onClose: () => void; repoPath: string; onRenamed: (e: Entry) => void }) {
  const { active, run, bump, toast } = useApp();
  const root = active!.root;
  const [tab, setTab] = useState<"preview" | "edit" | "history">("preview");
  const [content, setContent] = useState<FileContent | null>(null);
  const [draft, setDraft] = useState<string>("");
  const [img, setImg] = useState<string | null>(null);
  const [dims, setDims] = useState<string | null>(null);
  const [info, setInfo] = useState<FileGitInfo | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [mdSource, setMdSource] = useState(false);
  const isImage = IMAGE_EXT.has(entry.ext);
  const dirty = content !== null && draft !== content.content;

  const load = useCallback(async () => {
    setErr(null);
    try {
      if (isImage) setImg(await api.dataUrl(root, entry.path));
      if (!isImage || entry.ext === "svg") {
        const c = await api.readText(root, entry.path);
        setContent(c);
        setDraft(c.content);
      }
    } catch (e) {
      setErr(errText(e));
    }
    if (active!.isRepo) api.fileInfo(active!.repoRoot!, repoPath).then(setInfo).catch(() => setInfo(null));
  }, [root, entry.path]);
  useEffect(() => { load(); }, [load]);

  const save = async () => {
    if (!content || !dirty) return;
    try {
      const e = await api.writeText(root, entry.path, draft, content.modified);
      setContent({ ...content, content: draft, modified: e.modified, size: e.size });
      toast({ kind: "success", title: `Saved ${entry.name}` });
      bump();
    } catch (e) {
      const msg = errText(e);
      if (msg.includes("changed on disk")) {
        const ok = await confirmDialog({ title: "File changed on disk", body: "Another program modified this file after you opened it. Overwrite it with your version?", confirm: "Overwrite", danger: true });
        if (ok) {
          const e2 = await run("Saving", () => api.writeText(root, entry.path, draft, null));
          if (e2) { setContent({ ...content, content: draft, modified: e2.modified }); bump(); }
        }
      } else toast({ kind: "error", title: "Save failed", detail: msg });
    }
  };

  const close = async () => {
    if (dirty && !(await confirmDialog({ title: "Discard unsaved changes?", body: `${entry.name} has unsaved edits.`, confirm: "Discard", danger: true }))) return;
    onClose();
  };

  const st = info?.status;
  const binary = content?.encoding === "binary";
  const lang = languageFor(entry.ext);
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-start gap-2 border-b border-line px-3 py-2">
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2 truncate font-semibold">{entry.name}{dirty && <span className="text-warn" title="Unsaved changes">●</span>}</div>
          <div className="mt-0.5 flex flex-wrap gap-x-3 gap-y-0.5 text-[11px] text-muted">
            <span>{entry.ext ? `.${entry.ext}` : "file"}</span>
            <span>{bytes(entry.size)}</span>
            <span title={fullDate(entry.modified)}>modified {ago(entry.modified)}</span>
            {content && !binary && <span>{content.encoding} · {content.lineEnding.toUpperCase()}</span>}
            {dims && <span>{dims}</span>}
            {info?.lfs && <Badge tone="accent">LFS</Badge>}
            {info?.ignored && <Badge>ignored</Badge>}
            {st && <Badge tone={st.conflicted ? "err" : st.untracked ? "ok" : "warn"}>{st.conflicted ? "conflict" : st.untracked ? "untracked" : st.staged && st.unstaged ? "staged + modified" : st.staged ? "staged" : "modified"}</Badge>}
            {active!.isRepo && info && !st && !info.ignored && <Badge tone="ok">committed</Badge>}
          </div>
        </div>
        <IconButton icon={ExternalLink} label="Open with default app" onClick={() => run("Opening", () => api.openExternal(root, entry.path))} />
        <IconButton icon={FolderOpen} label="Reveal in file manager" onClick={() => run("Revealing", () => api.reveal(root, entry.path))} />
        <IconButton icon={X} label="Close" onClick={close} />
      </div>
      <Tabs
        tabs={[
          { id: "preview" as const, label: "Preview" },
          ...(!isImage && !binary ? [{ id: "edit" as const, label: "Edit" }] : []),
          ...(active!.isRepo ? [{ id: "history" as const, label: "History", count: info?.history.length }] : []),
        ]}
        value={tab}
        onChange={setTab}
      />
      <div className="min-h-0 flex-1 overflow-hidden">
        {err ? <ErrorBox error={err} onRetry={load} /> : tab === "history" ? (
          <div className="h-full overflow-auto">
            {!info ? <Skeleton /> : info.history.length === 0 ? <Empty icon={History} title="No history yet">This file has not been committed.</Empty> : info.history.map((c) => (
              <div key={c.sha} className="border-b border-line/60 px-3 py-2">
                <div className="truncate text-[13px]">{c.subject}</div>
                <div className="text-[11px] text-muted"><span className="font-mono">{c.short}</span> · {c.author} · {ago(c.date * 1000)}</div>
              </div>
            ))}
          </div>
        ) : tab === "edit" && content ? (
          <div className="flex h-full flex-col">
            <div className="flex items-center gap-2 border-b border-line px-3 py-1.5">
              <Button size="sm" variant="primary" icon={Save} disabled={!dirty} onClick={save}>Save</Button>
              <Button size="sm" disabled={!dirty} onClick={() => setDraft(content.content)}>Revert</Button>
              <span className="text-[11px] text-muted">{content.truncated ? "File is truncated — editing disabled for safety." : "Ctrl+S to save. Writes are atomic."}</span>
            </div>
            <div className="min-h-0 flex-1">
              <CodeEditor value={draft} language={lang} onChange={setDraft} onSave={save} readOnly={content.truncated} />
            </div>
          </div>
        ) : isImage && img ? (
          <div className="flex h-full items-center justify-center overflow-auto p-4" style={{ backgroundImage: "repeating-conic-gradient(var(--gd-surface2) 0% 25%, transparent 0% 50%)", backgroundSize: "16px 16px" }}>
            <img src={img} alt={entry.name} className="max-h-full max-w-full object-contain" onLoad={(e) => setDims(`${e.currentTarget.naturalWidth} × ${e.currentTarget.naturalHeight}px`)} />
          </div>
        ) : content === null ? <Skeleton /> : binary ? (
          <Empty icon={File} title="Binary file">No preview available. Use “Open with default app”.</Empty>
        ) : entry.ext === "md" || entry.ext === "markdown" ? (
          <div className="flex h-full flex-col">
            <div className="flex justify-end border-b border-line px-3 py-1"><Button size="sm" variant="ghost" onClick={() => setMdSource(!mdSource)}>{mdSource ? "Rendered" : "Source"}</Button></div>
            <div className="min-h-0 flex-1 overflow-auto p-4">{mdSource ? <pre className="selectable whitespace-pre-wrap font-mono text-xs">{content.content}</pre> : <Markdown source={content.content} />}</div>
          </div>
        ) : entry.ext === "json" ? (
          <JsonPreview text={content.content} />
        ) : (
          <CodeEditor value={content.content} language={lang} onChange={() => {}} readOnly />
        )}
      </div>
      {content?.truncated && <div className="border-t border-line px-3 py-1 text-[11px] text-warn">Showing the first 5 MB of {bytes(content.size)}.</div>}
    </div>
  );
}

function JsonPreview({ text }: { text: string }) {
  const pretty = useMemo(() => {
    try {
      return { ok: true, text: JSON.stringify(JSON.parse(text), null, 2) };
    } catch (e) {
      return { ok: false, text, error: String(e) };
    }
  }, [text]);
  return (
    <div className="flex h-full flex-col">
      {!pretty.ok && <div className="border-b border-line px-3 py-1 text-[11px] text-err">Invalid JSON: {(pretty as any).error}</div>}
      <div className="min-h-0 flex-1"><CodeEditor value={pretty.text} language="json" onChange={() => {}} readOnly /></div>
    </div>
  );
}
