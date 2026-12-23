// SPDX-License-Identifier: Apache-2.0
//! Project recognition, `.gitignore` templates, Git LFS suggestions and task
//! discovery.

use crate::fsops::walk_files;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Debug, Clone, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "kebab-case")]
pub enum ProjectKind {
    Rust,
    Node,
    Pnpm,
    Yarn,
    Python,
    Tauri,
    React,
    Unity,
    VrchatVcc,
    Resonite,
    Git,
}

impl ProjectKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Rust => "Rust / Cargo",
            Self::Node => "Node.js / npm",
            Self::Pnpm => "pnpm",
            Self::Yarn => "Yarn",
            Self::Python => "Python",
            Self::Tauri => "Tauri",
            Self::React => "React",
            Self::Unity => "Unity",
            Self::VrchatVcc => "VRChat Creator Companion",
            Self::Resonite => "Resonite assets",
            Self::Git => "Git repository",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    /// Stable id, e.g. `npm:build` or `cargo:test`.
    pub id: String,
    pub label: String,
    /// Program to execute (never a shell).
    pub program: String,
    pub args: Vec<String>,
    /// build | test | lint | run | other
    pub group: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    pub kinds: Vec<ProjectKind>,
    pub labels: Vec<String>,
    pub tasks: Vec<Task>,
    pub has_readme: bool,
    pub has_license: bool,
    pub has_gitignore: bool,
}

fn exists(root: &Path, p: &str) -> bool {
    root.join(p).exists()
}

/// Detect project types from marker files at the root (shallow, fast).
pub fn detect(root: &Path) -> ProjectInfo {
    let mut kinds = BTreeSet::new();
    if exists(root, ".git") {
        kinds.insert(ProjectKind::Git);
    }
    if exists(root, "Cargo.toml") {
        kinds.insert(ProjectKind::Rust);
    }
    let pkg = std::fs::read_to_string(root.join("package.json")).ok();
    if pkg.is_some() {
        kinds.insert(ProjectKind::Node);
        if exists(root, "pnpm-lock.yaml") {
            kinds.insert(ProjectKind::Pnpm);
        }
        if exists(root, "yarn.lock") {
            kinds.insert(ProjectKind::Yarn);
        }
    }
    if let Some(p) = &pkg {
        if p.contains("\"react\"") {
            kinds.insert(ProjectKind::React);
        }
        if p.contains("@tauri-apps/") {
            kinds.insert(ProjectKind::Tauri);
        }
    }
    if exists(root, "src-tauri/tauri.conf.json") || exists(root, "tauri.conf.json") {
        kinds.insert(ProjectKind::Tauri);
    }
    if ["pyproject.toml", "requirements.txt", "setup.py", "Pipfile"]
        .iter()
        .any(|f| exists(root, f))
    {
        kinds.insert(ProjectKind::Python);
    }
    if exists(root, "Assets") && exists(root, "ProjectSettings/ProjectVersion.txt") {
        kinds.insert(ProjectKind::Unity);
    }
    if exists(root, "Packages/vpm-manifest.json") {
        kinds.insert(ProjectKind::VrchatVcc);
    }
    if let Ok(rd) = std::fs::read_dir(root) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if n.ends_with(".resonitepackage") {
                kinds.insert(ProjectKind::Resonite);
            }
        }
    }
    let listing: Vec<String> = std::fs::read_dir(root)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().to_lowercase())
                .collect()
        })
        .unwrap_or_default();
    let has = |prefix: &str| listing.iter().any(|n| n.starts_with(prefix));
    let kinds: Vec<_> = kinds.into_iter().collect();
    ProjectInfo {
        labels: kinds.iter().map(|k| k.label().to_string()).collect(),
        tasks: tasks(root, &kinds, pkg.as_deref()),
        has_readme: has("readme"),
        has_license: has("license") || has("licence") || has("copying"),
        has_gitignore: listing.iter().any(|n| n == ".gitignore"),
        kinds,
    }
}

fn group_for(name: &str) -> &'static str {
    let n = name.to_lowercase();
    if n.contains("test") {
        "test"
    } else if n.contains("lint")
        || n.contains("fmt")
        || n.contains("format")
        || n.contains("typecheck")
    {
        "lint"
    } else if n.contains("build") || n.contains("bundle") {
        "build"
    } else if n.contains("dev") || n.contains("start") || n.contains("serve") {
        "run"
    } else {
        "other"
    }
}

fn tasks(root: &Path, kinds: &[ProjectKind], pkg: Option<&str>) -> Vec<Task> {
    let mut out = Vec::new();
    if let Some(pkg) = pkg {
        let runner = if kinds.contains(&ProjectKind::Pnpm) {
            "pnpm"
        } else if kinds.contains(&ProjectKind::Yarn) {
            "yarn"
        } else {
            "npm"
        };
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(pkg) {
            if let Some(scripts) = v.get("scripts").and_then(|s| s.as_object()) {
                for name in scripts.keys() {
                    out.push(Task {
                        id: format!("{runner}:{name}"),
                        label: format!("{runner} run {name}"),
                        program: runner.into(),
                        args: vec!["run".into(), name.clone()],
                        group: group_for(name).into(),
                    });
                }
            }
        }
    }
    if root.join("Cargo.toml").exists() {
        for (name, args, group) in [
            ("build", vec!["build"], "build"),
            ("test", vec!["test"], "test"),
            ("check", vec!["check"], "lint"),
            ("clippy", vec!["clippy", "--all-targets"], "lint"),
            ("fmt --check", vec!["fmt", "--all", "--check"], "lint"),
            ("build --release", vec!["build", "--release"], "build"),
        ] {
            out.push(Task {
                id: format!("cargo:{name}"),
                label: format!("cargo {name}"),
                program: "cargo".into(),
                args: args.into_iter().map(String::from).collect(),
                group: group.into(),
            });
        }
    }
    out
}

const IGNORE_COMMON: &str = "# OS\n.DS_Store\nThumbs.db\ndesktop.ini\n\n# Secrets\n.env\n.env.*\n!.env.example\n*.pem\n*.key\n*.pfx\n\n# Editors\n.idea/\n.vscode/*\n!.vscode/extensions.json\n*.swp\n";
const IGNORE_RUST: &str = "# Rust\n/target/\n**/*.rs.bk\n";
const IGNORE_NODE: &str = "# Node\nnode_modules/\ndist/\nbuild/\n.vite/\ncoverage/\nnpm-debug.log*\nyarn-error.log*\npnpm-debug.log*\n*.tsbuildinfo\n";
const IGNORE_PYTHON: &str =
    "# Python\n__pycache__/\n*.py[cod]\n.venv/\nvenv/\n.pytest_cache/\n*.egg-info/\n.mypy_cache/\n";
const IGNORE_TAURI: &str = "# Tauri\nsrc-tauri/target/\nsrc-tauri/gen/schemas/\n";
const IGNORE_UNITY: &str = "# Unity\n/[Ll]ibrary/\n/[Tt]emp/\n/[Oo]bj/\n/[Bb]uild/\n/[Bb]uilds/\n/[Ll]ogs/\n/[Uu]ser[Ss]ettings/\n/[Mm]emoryCaptures/\n/[Rr]ecordings/\n*.csproj\n*.sln\n*.suo\n*.user\n*.pidb\n*.booproj\n*.unityproj\n*.apk\n*.aab\n*.unitypackage\ncrashlytics-build.properties\n/[Aa]ssets/[Ss]treamingAssets/aa*\n";
const IGNORE_VCC: &str = "# VRChat Creator Companion\n/Packages/*/\n!/Packages/vpm-manifest.json\n!/Packages/packages-lock.json\n";

/// Build a suggested `.gitignore` for the detected kinds.
pub fn gitignore_template(kinds: &[ProjectKind]) -> String {
    let mut parts = vec![IGNORE_COMMON];
    for k in kinds {
        match k {
            ProjectKind::Rust => parts.push(IGNORE_RUST),
            ProjectKind::Node => parts.push(IGNORE_NODE),
            ProjectKind::Python => parts.push(IGNORE_PYTHON),
            ProjectKind::Tauri => parts.push(IGNORE_TAURI),
            ProjectKind::Unity => parts.push(IGNORE_UNITY),
            ProjectKind::VrchatVcc => parts.push(IGNORE_VCC),
            _ => {}
        }
    }
    parts.join("\n")
}

/// Extensions that are almost always binary assets better kept in LFS.
const LFS_EXTS: &[&str] = &[
    "psd",
    "fbx",
    "blend",
    "obj",
    "tga",
    "tif",
    "tiff",
    "exr",
    "hdr",
    "wav",
    "mp3",
    "ogg",
    "mp4",
    "mov",
    "avi",
    "zip",
    "7z",
    "unitypackage",
    "png",
    "jpg",
    "jpeg",
    "ttf",
    "otf",
    "dll",
    "so",
    "dylib",
    "exe",
    "resonitepackage",
    "glb",
    "gltf",
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LargeFile {
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LfsSuggestion {
    /// Patterns like `*.psd` suggested for `git lfs track`.
    pub patterns: Vec<String>,
    /// Files above the warning threshold.
    pub large_files: Vec<LargeFile>,
    /// Files above GitHub's hard 100 MB limit.
    pub blocked_files: Vec<LargeFile>,
}

pub const LARGE_FILE_WARN: u64 = 10 * 1024 * 1024;
pub const GITHUB_FILE_LIMIT: u64 = 100 * 1024 * 1024;

/// Scan for large files and suggest LFS patterns.
pub fn lfs_suggestions(root: &Path, kinds: &[ProjectKind]) -> LfsSuggestion {
    let mut patterns = BTreeSet::new();
    let mut large = Vec::new();
    let mut blocked = Vec::new();
    let unity = kinds
        .iter()
        .any(|k| matches!(k, ProjectKind::Unity | ProjectKind::VrchatVcc));
    walk_files(root, true, |p, m| {
        let rel = p
            .strip_prefix(root)
            .unwrap_or(p)
            .to_string_lossy()
            .replace('\\', "/");
        let ext = p
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let big = m.len() >= LARGE_FILE_WARN;
        if big {
            let lf = LargeFile {
                path: rel.clone(),
                size: m.len(),
            };
            if m.len() >= GITHUB_FILE_LIMIT {
                blocked.push(lf.clone());
            }
            large.push(lf);
        }
        if !ext.is_empty() && LFS_EXTS.contains(&ext.as_str()) && (big || unity) {
            patterns.insert(format!("*.{ext}"));
        }
    });
    large.sort_by_key(|f| std::cmp::Reverse(f.size));
    LfsSuggestion {
        patterns: patterns.into_iter().collect(),
        large_files: large,
        blocked_files: blocked,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn detects_node_rust_and_tasks() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("Cargo.toml"), "[package]").unwrap();
        fs::write(
            d.path().join("package.json"),
            r#"{"scripts":{"build":"vite build","test":"vitest"},"dependencies":{"react":"19"}}"#,
        )
        .unwrap();
        fs::write(d.path().join("README.md"), "").unwrap();
        let info = detect(d.path());
        assert!(info.kinds.contains(&ProjectKind::Rust));
        assert!(info.kinds.contains(&ProjectKind::Node));
        assert!(info.kinds.contains(&ProjectKind::React));
        assert!(info.has_readme && !info.has_license);
        assert!(info
            .tasks
            .iter()
            .any(|t| t.id == "npm:build" && t.group == "build"));
        assert!(info.tasks.iter().any(|t| t.id == "cargo:test"));
    }

    #[test]
    fn detects_unity_vcc() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("Assets")).unwrap();
        fs::create_dir_all(d.path().join("ProjectSettings")).unwrap();
        fs::create_dir_all(d.path().join("Packages")).unwrap();
        fs::write(
            d.path().join("ProjectSettings/ProjectVersion.txt"),
            "m_EditorVersion: 2022.3",
        )
        .unwrap();
        fs::write(d.path().join("Packages/vpm-manifest.json"), "{}").unwrap();
        fs::write(d.path().join("Assets/tex.psd"), "x").unwrap();
        let info = detect(d.path());
        assert!(info.kinds.contains(&ProjectKind::Unity));
        assert!(info.kinds.contains(&ProjectKind::VrchatVcc));
        let gi = gitignore_template(&info.kinds);
        assert!(gi.contains("/[Ll]ibrary/"));
        let lfs = lfs_suggestions(d.path(), &info.kinds);
        assert_eq!(lfs.patterns, vec!["*.psd"]);
    }
}
