// SPDX-License-Identifier: Apache-2.0
//! Safe file operations confined to a [`Workspace`].
//!
//! * Writes are atomic (temp file + rename) and can detect external changes.
//! * Deletes go to the OS recycle bin.
//! * Nothing is overwritten silently: create/rename/move/copy fail on conflict.
//! * Unity `.meta` sidecar files follow their asset on rename/move/copy/delete.

use crate::paths::{validate_name, Workspace};
use crate::{Error, Result};
use base64::Engine;
use serde::Serialize;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Directories never descended into by search.
pub const SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "Library",
    "Temp",
    "obj",
    ".vite",
    "dist",
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub hidden: bool,
    pub size: u64,
    pub modified: i64,
    pub ext: String,
}

fn mtime_ms(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn is_hidden(name: &str, _meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if _meta.file_attributes() & 0x2 != 0 {
            return true;
        }
    }
    name.starts_with('.')
}

fn entry_for(ws: &Workspace, path: &Path) -> Result<Entry> {
    let lmeta = fs::symlink_metadata(path)?;
    let is_symlink = lmeta.file_type().is_symlink();
    let meta = if is_symlink {
        fs::metadata(path).unwrap_or(lmeta.clone())
    } else {
        lmeta
    };
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(Entry {
        ext: if meta.is_dir() {
            String::new()
        } else {
            path.extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default()
        },
        hidden: is_hidden(&name, &meta),
        name,
        path: ws.relative(path),
        is_dir: meta.is_dir(),
        is_symlink,
        size: if meta.is_dir() { 0 } else { meta.len() },
        modified: mtime_ms(&meta),
    })
}

/// List a directory. Directories first, then files, alphabetical.
pub fn list_dir(ws: &Workspace, rel: &str, show_hidden: bool) -> Result<Vec<Entry>> {
    let dir = ws.resolve(rel)?;
    if !dir.is_dir() {
        return Err(Error::NotFound(rel.to_string()));
    }
    let mut out = Vec::new();
    for item in fs::read_dir(&dir)? {
        let item = item?;
        let Ok(e) = entry_for(ws, &item.path()) else {
            continue;
        };
        if !show_hidden && (e.hidden || e.name == ".git") {
            continue;
        }
        out.push(e);
    }
    out.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(out)
}

pub fn stat(ws: &Workspace, rel: &str) -> Result<Entry> {
    let p = ws.resolve(rel)?;
    if p.symlink_metadata().is_err() {
        return Err(Error::NotFound(rel.into()));
    }
    entry_for(ws, &p)
}

fn child(ws: &Workspace, parent_rel: &str, name: &str) -> Result<PathBuf> {
    validate_name(name)?;
    let parent = ws.resolve(parent_rel)?;
    if !parent.is_dir() {
        return Err(Error::NotFound(parent_rel.into()));
    }
    let target = parent.join(name);
    if target.symlink_metadata().is_ok() {
        return Err(Error::AlreadyExists(ws.relative(&target)));
    }
    Ok(target)
}

pub fn create_file(ws: &Workspace, parent_rel: &str, name: &str) -> Result<Entry> {
    let p = child(ws, parent_rel, name)?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&p)?;
    entry_for(ws, &p)
}

pub fn create_dir(ws: &Workspace, parent_rel: &str, name: &str) -> Result<Entry> {
    let p = child(ws, parent_rel, name)?;
    fs::create_dir(&p)?;
    entry_for(ws, &p)
}

fn meta_sidecar(p: &Path) -> Option<PathBuf> {
    let name = p.file_name()?.to_string_lossy().into_owned();
    if name.ends_with(".meta") {
        return None;
    }
    let s = p.with_file_name(format!("{name}.meta"));
    s.is_file().then_some(s)
}

fn guard_root(ws: &Workspace, p: &Path, rel: &str) -> Result<()> {
    if p == ws.root() {
        return Err(Error::Other(format!(
            "refusing to modify the workspace root ({rel})"
        )));
    }
    Ok(())
}

/// Rename an entry in place (new name only, same folder).
pub fn rename(ws: &Workspace, rel: &str, new_name: &str) -> Result<Entry> {
    validate_name(new_name)?;
    let src = ws.resolve(rel)?;
    guard_root(ws, &src, rel)?;
    if src.symlink_metadata().is_err() {
        return Err(Error::NotFound(rel.into()));
    }
    let dst = src.with_file_name(new_name);
    let case_only = dst.to_string_lossy().to_lowercase() == src.to_string_lossy().to_lowercase();
    if dst.symlink_metadata().is_ok() && !case_only {
        return Err(Error::AlreadyExists(ws.relative(&dst)));
    }
    let sidecar = meta_sidecar(&src);
    fs::rename(&src, &dst)?;
    if let Some(m) = sidecar {
        let _ = fs::rename(&m, dst.with_file_name(format!("{new_name}.meta")));
    }
    entry_for(ws, &dst)
}

/// Move entries into a destination folder.
pub fn move_into(ws: &Workspace, rels: &[String], dest_rel: &str) -> Result<Vec<Entry>> {
    let dest = ws.resolve(dest_rel)?;
    if !dest.is_dir() {
        return Err(Error::NotFound(dest_rel.into()));
    }
    let mut out = Vec::new();
    for rel in rels {
        let src = ws.resolve(rel)?;
        guard_root(ws, &src, rel)?;
        if dest.starts_with(&src) {
            return Err(Error::Other(format!("cannot move {rel} into itself")));
        }
        let name = src
            .file_name()
            .ok_or_else(|| Error::InvalidName(rel.clone()))?;
        let dst = dest.join(name);
        if dst == src {
            continue;
        }
        if dst.symlink_metadata().is_ok() {
            return Err(Error::AlreadyExists(ws.relative(&dst)));
        }
        let sidecar = meta_sidecar(&src);
        fs::rename(&src, &dst)?;
        if let Some(m) = sidecar {
            let _ = fs::rename(&m, dest.join(m.file_name().unwrap()));
        }
        out.push(entry_for(ws, &dst)?);
    }
    Ok(out)
}

fn copy_recursive(src: &Path, dst: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if meta.file_type().is_symlink() {
        return Ok(()); // never follow symlinks while copying
    }
    if meta.is_dir() {
        fs::create_dir(dst)?;
        for e in fs::read_dir(src)? {
            let e = e?;
            copy_recursive(&e.path(), &dst.join(e.file_name()))?;
        }
    } else {
        fs::copy(src, dst)?;
    }
    Ok(())
}

/// Pick a non-conflicting name like `file copy.txt`, `file copy 2.txt`.
fn unique_copy_name(dest: &Path, name: &str) -> PathBuf {
    let p = Path::new(name);
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = p
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let first = dest.join(name);
    if first.symlink_metadata().is_err() {
        return first;
    }
    for i in 1.. {
        let n = if i == 1 {
            format!("{stem} copy{ext}")
        } else {
            format!("{stem} copy {i}{ext}")
        };
        let c = dest.join(n);
        if c.symlink_metadata().is_err() {
            return c;
        }
    }
    unreachable!()
}

/// Copy entries into a destination folder; never overwrites.
pub fn copy_into(ws: &Workspace, rels: &[String], dest_rel: &str) -> Result<Vec<Entry>> {
    let dest = ws.resolve(dest_rel)?;
    if !dest.is_dir() {
        return Err(Error::NotFound(dest_rel.into()));
    }
    let mut out = Vec::new();
    for rel in rels {
        let src = ws.resolve(rel)?;
        guard_root(ws, &src, rel)?;
        if dest.starts_with(&src) {
            return Err(Error::Other(format!("cannot copy {rel} into itself")));
        }
        let name = src
            .file_name()
            .ok_or_else(|| Error::InvalidName(rel.clone()))?
            .to_string_lossy()
            .into_owned();
        let dst = unique_copy_name(&dest, &name);
        copy_recursive(&src, &dst)?;
        out.push(entry_for(ws, &dst)?);
    }
    Ok(out)
}

/// Copy external paths (e.g. dropped from the OS) into the workspace.
pub fn import_external(ws: &Workspace, sources: &[PathBuf], dest_rel: &str) -> Result<Vec<Entry>> {
    let dest = ws.resolve(dest_rel)?;
    let mut out = Vec::new();
    for src in sources {
        let name = src
            .file_name()
            .ok_or_else(|| Error::InvalidName(src.display().to_string()))?
            .to_string_lossy()
            .into_owned();
        let dst = unique_copy_name(&dest, &name);
        copy_recursive(src, &dst)?;
        out.push(entry_for(ws, &dst)?);
    }
    Ok(out)
}

/// Send entries to the OS recycle bin (recoverable).
pub fn trash_entries(ws: &Workspace, rels: &[String]) -> Result<usize> {
    let mut paths = Vec::new();
    for rel in rels {
        let p = ws.resolve(rel)?;
        guard_root(ws, &p, rel)?;
        if p.symlink_metadata().is_err() {
            return Err(Error::NotFound(rel.clone()));
        }
        if let Some(m) = meta_sidecar(&p) {
            paths.push(m);
        }
        paths.push(p);
    }
    let n = paths.len();
    trash::delete_all(&paths)
        .map_err(|e| Error::Other(format!("could not move to recycle bin: {e}")))?;
    Ok(n)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileContent {
    pub path: String,
    /// "utf-8", "utf-8-bom", "utf-16le", "utf-16be" or "binary".
    pub encoding: String,
    pub content: String,
    pub truncated: bool,
    pub size: u64,
    pub modified: i64,
    pub line_ending: String,
}

/// Read a file as text for preview/editing. Binary files return empty content.
pub fn read_text(ws: &Workspace, rel: &str, max_bytes: u64) -> Result<FileContent> {
    let p = ws.resolve(rel)?;
    let meta = fs::metadata(&p)?;
    if meta.is_dir() {
        return Err(Error::Other(format!("{rel} is a folder")));
    }
    let mut buf = Vec::new();
    use std::io::Read;
    fs::File::open(&p)?.take(max_bytes).read_to_end(&mut buf)?;
    let truncated = meta.len() > max_bytes;
    let (encoding, content) = decode(&buf);
    let line_ending = if content.contains("\r\n") {
        "crlf"
    } else {
        "lf"
    }
    .to_string();
    Ok(FileContent {
        path: ws.relative(&p),
        encoding,
        content,
        truncated,
        size: meta.len(),
        modified: mtime_ms(&meta),
        line_ending,
    })
}

fn decode(buf: &[u8]) -> (String, String) {
    if buf.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return (
            "utf-8-bom".into(),
            String::from_utf8_lossy(&buf[3..]).into_owned(),
        );
    }
    if buf.starts_with(&[0xFF, 0xFE]) || buf.starts_with(&[0xFE, 0xFF]) {
        let le = buf[0] == 0xFF;
        let units: Vec<u16> = buf[2..]
            .chunks_exact(2)
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        return (
            (if le { "utf-16le" } else { "utf-16be" }).into(),
            String::from_utf16_lossy(&units),
        );
    }
    if buf.iter().take(8000).any(|b| *b == 0) {
        return ("binary".into(), String::new());
    }
    match std::str::from_utf8(buf) {
        Ok(s) => ("utf-8".into(), s.to_string()),
        Err(e) if e.error_len().is_none() => {
            ("utf-8".into(), String::from_utf8_lossy(buf).into_owned())
        }
        Err(_) => ("latin-1".into(), buf.iter().map(|b| *b as char).collect()),
    }
}

/// Atomically write text. If `expected_modified` is set and the file's mtime
/// differs, the write is refused with [`Error::Conflict`].
pub fn write_text(
    ws: &Workspace,
    rel: &str,
    content: &str,
    expected_modified: Option<i64>,
) -> Result<Entry> {
    let p = ws.resolve(rel)?;
    guard_root(ws, &p, rel)?;
    let mut bom = false;
    if let Ok(meta) = fs::metadata(&p) {
        if meta.is_dir() {
            return Err(Error::Other(format!("{rel} is a folder")));
        }
        if let Some(exp) = expected_modified {
            if mtime_ms(&meta) != exp {
                return Err(Error::Conflict(rel.into()));
            }
        }
        let mut head = [0u8; 3];
        use std::io::Read;
        if fs::File::open(&p)?.read(&mut head)? == 3 && head == [0xEF, 0xBB, 0xBF] {
            bom = true;
        }
    }
    let dir = p.parent().ok_or_else(|| Error::Other("no parent".into()))?;
    let tmp = dir.join(format!(
        ".{}.gitdrop-tmp-{}",
        p.file_name().unwrap().to_string_lossy(),
        uuid::Uuid::new_v4().simple()
    ));
    {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        if bom {
            f.write_all(&[0xEF, 0xBB, 0xBF])?;
        }
        f.write_all(content.as_bytes())?;
        f.sync_all()?;
    }
    if let Err(e) = fs::rename(&tmp, &p) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    entry_for(ws, &p)
}

/// Read a file as a base64 `data:` URL (for image previews). Limited size.
pub fn read_data_url(ws: &Workspace, rel: &str, max_bytes: u64) -> Result<String> {
    let p = ws.resolve(rel)?;
    let meta = fs::metadata(&p)?;
    if meta.len() > max_bytes {
        return Err(Error::Other(format!(
            "file too large to preview ({} bytes)",
            meta.len()
        )));
    }
    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        _ => "application/octet-stream",
    };
    let bytes = fs::read(&p)?;
    Ok(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub path: String,
    pub line: usize,
    pub text: String,
}

/// Search file names (and optionally contents) under `rel`.
/// Case-insensitive substring match. Bounded by `limit` results.
pub fn search(
    ws: &Workspace,
    rel: &str,
    query: &str,
    contents: bool,
    limit: usize,
) -> Result<Vec<SearchHit>> {
    let start = ws.resolve(rel)?;
    let q = query.to_lowercase();
    let mut hits = Vec::new();
    if q.is_empty() {
        return Ok(hits);
    }
    let mut stack = vec![start];
    let mut visited = 0usize;
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for item in rd.flatten() {
            visited += 1;
            if hits.len() >= limit || visited > 200_000 {
                return Ok(hits);
            }
            let name = item.file_name().to_string_lossy().into_owned();
            let Ok(ft) = item.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let path = item.path();
            if ft.is_dir() && !SKIP_DIRS.contains(&name.as_str()) {
                stack.push(path.clone());
            }
            if name.to_lowercase().contains(&q) {
                hits.push(SearchHit {
                    path: ws.relative(&path),
                    line: 0,
                    text: name.clone(),
                });
            }
            if contents && ft.is_file() {
                let Ok(meta) = item.metadata() else { continue };
                if meta.len() > 1024 * 1024 {
                    continue;
                }
                let Ok(bytes) = fs::read(&path) else { continue };
                if bytes.iter().take(4000).any(|b| *b == 0) {
                    continue;
                }
                let text = String::from_utf8_lossy(&bytes);
                for (i, line) in text.lines().enumerate() {
                    if line.to_lowercase().contains(&q) {
                        hits.push(SearchHit {
                            path: ws.relative(&path),
                            line: i + 1,
                            text: line.trim().chars().take(200).collect(),
                        });
                        if hits.len() >= limit {
                            return Ok(hits);
                        }
                    }
                }
            }
        }
    }
    Ok(hits)
}

/// Walk files (not following symlinks, skipping heavy dirs) and call `f`.
pub fn walk_files(root: &Path, skip_git: bool, mut f: impl FnMut(&Path, &fs::Metadata)) {
    let mut stack = vec![root.to_path_buf()];
    let mut count = 0usize;
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for item in rd.flatten() {
            count += 1;
            if count > 500_000 {
                return;
            }
            let Ok(ft) = item.file_type() else { continue };
            let name = item.file_name();
            let name = name.to_string_lossy();
            if ft.is_dir() {
                if (skip_git && name == ".git")
                    || SKIP_DIRS.iter().any(|s| *s != ".git" && *s == name)
                {
                    continue;
                }
                stack.push(item.path());
            } else if ft.is_file() {
                if let Ok(m) = item.metadata() {
                    f(&item.path(), &m);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws() -> (tempfile::TempDir, Workspace) {
        let d = tempfile::tempdir().unwrap();
        let w = Workspace::open(d.path()).unwrap();
        (d, w)
    }

    #[test]
    fn create_list_rename_move_copy() {
        let (_d, w) = ws();
        create_dir(&w, "", "src").unwrap();
        create_file(&w, "src", "a.txt").unwrap();
        assert!(create_file(&w, "src", "a.txt").is_err(), "no overwrite");
        write_text(&w, "src/a.txt", "hello", None).unwrap();
        let l = list_dir(&w, "src", false).unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].size, 5);
        rename(&w, "src/a.txt", "b.txt").unwrap();
        assert!(w.resolve("src/b.txt").unwrap().exists());
        create_dir(&w, "", "dest").unwrap();
        copy_into(&w, &["src/b.txt".into()], "dest").unwrap();
        copy_into(&w, &["src/b.txt".into()], "dest").unwrap();
        let names: Vec<_> = list_dir(&w, "dest", false)
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names, vec!["b copy.txt", "b.txt"]);
        move_into(&w, &["src/b.txt".into()], "").unwrap();
        assert!(w.resolve("b.txt").unwrap().exists());
        assert!(move_into(&w, &["dest".into()], "dest").is_err());
        assert!(rename(&w, "", "x").is_err(), "root is protected");
    }

    #[test]
    fn unity_meta_follows() {
        let (_d, w) = ws();
        write_text(&w, "Hero.prefab", "x", None).unwrap();
        write_text(&w, "Hero.prefab.meta", "guid: 1", None).unwrap();
        rename(&w, "Hero.prefab", "Villain.prefab").unwrap();
        assert!(w.resolve("Villain.prefab.meta").unwrap().exists());
        assert!(!w.resolve("Hero.prefab.meta").unwrap().exists());
    }

    #[test]
    fn write_conflict_detection() {
        let (_d, w) = ws();
        let e = write_text(&w, "f.txt", "one", None).unwrap();
        assert!(write_text(&w, "f.txt", "two", Some(e.modified - 5000)).is_err());
        write_text(&w, "f.txt", "two", Some(e.modified)).unwrap();
        let c = read_text(&w, "f.txt", 1024).unwrap();
        assert_eq!(c.content, "two");
        assert_eq!(c.encoding, "utf-8");
    }

    #[test]
    fn bom_is_preserved() {
        let (d, w) = ws();
        fs::write(d.path().join("b.txt"), [0xEF, 0xBB, 0xBF, b'h', b'i']).unwrap();
        let c = read_text(&w, "b.txt", 100).unwrap();
        assert_eq!(c.encoding, "utf-8-bom");
        assert_eq!(c.content, "hi");
        write_text(&w, "b.txt", "yo", None).unwrap();
        assert_eq!(
            fs::read(d.path().join("b.txt")).unwrap(),
            vec![0xEF, 0xBB, 0xBF, b'y', b'o']
        );
    }

    #[test]
    fn search_names_and_contents() {
        let (_d, w) = ws();
        create_dir(&w, "", "node_modules").unwrap();
        write_text(&w, "node_modules/needle.js", "needle", None).unwrap();
        write_text(&w, "readme.md", "find the Needle here", None).unwrap();
        write_text(&w, "needle.txt", "", None).unwrap();
        let h = search(&w, "", "needle", true, 50).unwrap();
        assert_eq!(h.len(), 2, "{h:?}");
        assert!(h.iter().any(|x| x.path == "readme.md" && x.line == 1));
    }

    #[test]
    fn hidden_filtering() {
        let (_d, w) = ws();
        write_text(&w, ".hidden", "", None).unwrap();
        write_text(&w, "shown", "", None).unwrap();
        assert_eq!(list_dir(&w, "", false).unwrap().len(), 1);
        assert_eq!(list_dir(&w, "", true).unwrap().len(), 2);
    }
}
