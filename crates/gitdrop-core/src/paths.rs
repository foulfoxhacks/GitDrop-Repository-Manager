// SPDX-License-Identifier: Apache-2.0
//! Workspace root confinement. Every file path coming from the UI or CLI is a
//! path *relative to the workspace root* and must be resolved through
//! [`Workspace::resolve`], which rejects absolute paths, `..` escapes and
//! symlinks that point outside the root.

use crate::{Error, Result};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Workspace {
    root: PathBuf,
}

/// Strip the Windows `\\?\` verbatim prefix that `canonicalize` adds, so
/// paths display normally and can be passed to external programs.
pub fn simplify(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    p
}

pub fn canonical(p: &Path) -> Result<PathBuf> {
    Ok(simplify(std::fs::canonicalize(p)?))
}

impl Workspace {
    /// Open a workspace rooted at an existing directory.
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref();
        if !root.is_dir() {
            return Err(Error::NotFound(root.display().to_string()));
        }
        Ok(Self {
            root: canonical(root)?,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Resolve a workspace-relative path to an absolute path inside the root.
    /// The target does not need to exist, but its nearest existing ancestor is
    /// canonicalized (following symlinks) and must lie inside the root.
    pub fn resolve(&self, rel: &str) -> Result<PathBuf> {
        let rel = rel.replace('\\', "/");
        let rel_path = Path::new(rel.trim_start_matches("./"));
        let mut clean = PathBuf::new();
        for c in rel_path.components() {
            match c {
                Component::Normal(s) => clean.push(s),
                Component::CurDir => {}
                Component::ParentDir => {
                    if !clean.pop() {
                        return Err(Error::PathEscape(rel.clone()));
                    }
                }
                Component::RootDir | Component::Prefix(_) => {
                    if rel.is_empty() || rel == "/" {
                        continue;
                    }
                    return Err(Error::PathEscape(rel.clone()));
                }
            }
        }
        let joined = self.root.join(&clean);
        // Find nearest existing ancestor and canonicalize it.
        let mut probe = joined.clone();
        let mut tail = Vec::new();
        loop {
            if probe.exists() || probe.symlink_metadata().is_ok() {
                break;
            }
            match (probe.file_name().map(|s| s.to_owned()), probe.parent()) {
                (Some(name), Some(parent)) => {
                    tail.push(name);
                    probe = parent.to_path_buf();
                }
                _ => return Err(Error::PathEscape(rel.clone())),
            }
        }
        let mut real = canonical(&probe).map_err(|_| Error::PathEscape(rel.clone()))?;
        if !real.starts_with(&self.root) {
            return Err(Error::PathEscape(rel.clone()));
        }
        for t in tail.into_iter().rev() {
            real.push(t);
        }
        Ok(real)
    }

    /// Convert an absolute path inside the workspace into a `/`-separated
    /// relative path.
    pub fn relative(&self, abs: &Path) -> String {
        abs.strip_prefix(&self.root)
            .unwrap_or(abs)
            .to_string_lossy()
            .replace('\\', "/")
    }
}

/// Validate a single file or folder name (no separators, no reserved names).
pub fn validate_name(name: &str) -> Result<()> {
    let bad = name.is_empty()
        || name == "."
        || name == ".."
        || name.len() > 255
        || name.chars().any(|c| {
            matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()
        })
        || name.ends_with(' ')
        || name.ends_with('.');
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if bad || reserved {
        return Err(Error::InvalidName(name.to_string()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal() {
        let d = tempfile::tempdir().unwrap();
        let ws = Workspace::open(d.path()).unwrap();
        assert!(ws.resolve("../outside").is_err());
        assert!(ws.resolve("a/../../x").is_err());
        assert!(ws.resolve("C:/Windows").is_err() || cfg!(not(windows)));
        assert!(ws.resolve("/etc/passwd").is_err());
    }

    #[test]
    fn resolves_inside() {
        let d = tempfile::tempdir().unwrap();
        let ws = Workspace::open(d.path()).unwrap();
        std::fs::create_dir(d.path().join("src")).unwrap();
        let p = ws.resolve("src/new.rs").unwrap();
        assert!(p.starts_with(ws.root()));
        assert_eq!(ws.relative(&p), "src/new.rs");
        assert_eq!(ws.resolve("").unwrap(), ws.root());
        assert!(ws.resolve("src/../src/x").is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_escape() {
        let d = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(out.path(), d.path().join("link")).unwrap();
        let ws = Workspace::open(d.path()).unwrap();
        assert!(ws.resolve("link/file").is_err());
    }

    #[test]
    fn names() {
        assert!(validate_name("main.rs").is_ok());
        assert!(validate_name("a/b").is_err());
        assert!(validate_name("..").is_err());
        assert!(validate_name("CON.txt").is_err());
        assert!(validate_name("trail.").is_err());
    }
}
