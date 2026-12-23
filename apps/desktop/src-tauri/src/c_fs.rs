// SPDX-License-Identifier: Apache-2.0
//! File-explorer commands. All paths are workspace-relative and confined.

use crate::{ws, Res, E};
use gitdrop_core::fsops::{self, Entry, FileContent, SearchHit};
use std::path::PathBuf;
use tauri_plugin_opener::OpenerExt;

const MAX_TEXT: u64 = 5 * 1024 * 1024;
const MAX_IMAGE: u64 = 20 * 1024 * 1024;

#[tauri::command]
pub fn fs_list(root: String, path: String, show_hidden: bool) -> Res<Vec<Entry>> {
    fsops::list_dir(&ws(&root)?, &path, show_hidden).e()
}

#[tauri::command]
pub fn fs_stat(root: String, path: String) -> Res<Entry> {
    fsops::stat(&ws(&root)?, &path).e()
}

#[tauri::command]
pub fn fs_create_file(root: String, parent: String, name: String) -> Res<Entry> {
    fsops::create_file(&ws(&root)?, &parent, &name).e()
}

#[tauri::command]
pub fn fs_create_dir(root: String, parent: String, name: String) -> Res<Entry> {
    fsops::create_dir(&ws(&root)?, &parent, &name).e()
}

#[tauri::command]
pub fn fs_rename(root: String, path: String, new_name: String) -> Res<Entry> {
    fsops::rename(&ws(&root)?, &path, &new_name).e()
}

#[tauri::command]
pub fn fs_move(root: String, paths: Vec<String>, dest: String) -> Res<Vec<Entry>> {
    fsops::move_into(&ws(&root)?, &paths, &dest).e()
}

#[tauri::command]
pub fn fs_copy(root: String, paths: Vec<String>, dest: String) -> Res<Vec<Entry>> {
    fsops::copy_into(&ws(&root)?, &paths, &dest).e()
}

/// Moves entries to the OS recycle bin (recoverable).
#[tauri::command]
pub fn fs_trash(root: String, paths: Vec<String>) -> Res<usize> {
    fsops::trash_entries(&ws(&root)?, &paths).e()
}

#[tauri::command]
pub fn fs_read_text(root: String, path: String) -> Res<FileContent> {
    fsops::read_text(&ws(&root)?, &path, MAX_TEXT).e()
}

#[tauri::command]
pub fn fs_write_text(
    root: String,
    path: String,
    content: String,
    expected_modified: Option<i64>,
) -> Res<Entry> {
    fsops::write_text(&ws(&root)?, &path, &content, expected_modified).e()
}

#[tauri::command]
pub fn fs_data_url(root: String, path: String) -> Res<String> {
    fsops::read_data_url(&ws(&root)?, &path, MAX_IMAGE).e()
}

#[tauri::command]
pub async fn fs_search(
    root: String,
    path: String,
    query: String,
    contents: bool,
) -> Res<Vec<SearchHit>> {
    tokio::task::spawn_blocking(move || {
        fsops::search(&ws(&root)?, &path, &query, contents, 500).e()
    })
    .await
    .e()?
}

/// Copy files dropped from the OS into the workspace (never overwrites).
#[tauri::command]
pub fn fs_import(root: String, sources: Vec<String>, dest: String) -> Res<Vec<Entry>> {
    let srcs: Vec<PathBuf> = sources
        .into_iter()
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .collect();
    fsops::import_external(&ws(&root)?, &srcs, &dest).e()
}

#[tauri::command]
pub fn fs_reveal(app: tauri::AppHandle, root: String, path: String) -> Res<()> {
    let p = ws(&root)?.resolve(&path).e()?;
    app.opener().reveal_item_in_dir(p).e()
}

/// Open a file with the OS default application. Executables and scripts are
/// refused so a click can never run code from a repository.
#[tauri::command]
pub fn fs_open_external(app: tauri::AppHandle, root: String, path: String) -> Res<()> {
    let p = ws(&root)?.resolve(&path).e()?;
    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    const BLOCKED: &[&str] = &[
        "exe", "bat", "cmd", "com", "ps1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "msi", "msc",
        "scr", "lnk", "hta", "cpl", "jar", "reg", "sh", "app", "command",
    ];
    if BLOCKED.contains(&ext.as_str()) {
        return Err(format!("GitDrop does not launch .{ext} files. Use Reveal in Explorer if you really want to run it."));
    }
    app.opener()
        .open_path(p.to_string_lossy(), None::<&str>)
        .e()
}

#[tauri::command]
pub fn fs_abs_path(root: String, path: String) -> Res<String> {
    Ok(ws(&root)?.resolve(&path).e()?.display().to_string())
}
