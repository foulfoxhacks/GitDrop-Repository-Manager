// SPDX-License-Identifier: Apache-2.0
//! Parsers for Git's machine-readable output formats.

use serde::Serialize;

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RepoStatus {
    pub branch: Option<String>,
    pub head_oid: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub detached: bool,
    pub initial: bool,
    pub entries: Vec<StatusEntry>,
    pub merging: bool,
    pub rebasing: bool,
    pub cherry_picking: bool,
    pub stash_count: usize,
}

impl RepoStatus {
    pub fn diverged(&self) -> bool {
        self.ahead > 0 && self.behind > 0
    }
    pub fn conflicted(&self) -> Vec<&StatusEntry> {
        self.entries.iter().filter(|e| e.conflicted).collect()
    }
    pub fn is_clean(&self) -> bool {
        self.entries.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StatusEntry {
    pub path: String,
    pub orig_path: Option<String>,
    /// Index status letter ('.' = unchanged), e.g. 'M', 'A', 'D', 'R'.
    pub index: char,
    /// Work-tree status letter.
    pub worktree: char,
    pub staged: bool,
    pub unstaged: bool,
    pub untracked: bool,
    pub conflicted: bool,
}

/// Parse `git status --porcelain=v2 --branch -z`.
pub fn parse_status_v2(raw: &str) -> RepoStatus {
    let mut st = RepoStatus::default();
    let mut it = raw.split('\0').filter(|s| !s.is_empty()).peekable();
    while let Some(rec) = it.next() {
        if let Some(h) = rec.strip_prefix("# ") {
            let (k, v) = h.split_once(' ').unwrap_or((h, ""));
            match k {
                "branch.oid" => {
                    if v == "(initial)" {
                        st.initial = true;
                    } else {
                        st.head_oid = Some(v.into());
                    }
                }
                "branch.head" => {
                    if v == "(detached)" {
                        st.detached = true;
                    } else {
                        st.branch = Some(v.into());
                    }
                }
                "branch.upstream" => st.upstream = Some(v.into()),
                "branch.ab" => {
                    for part in v.split_whitespace() {
                        if let Some(n) = part.strip_prefix('+') {
                            st.ahead = n.parse().unwrap_or(0);
                        } else if let Some(n) = part.strip_prefix('-') {
                            st.behind = n.parse().unwrap_or(0);
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        let kind = rec.as_bytes()[0];
        match kind {
            b'1' | b'2' | b'u' => {
                let fields_before_path = match kind {
                    b'1' => 8,
                    b'2' => 9,
                    _ => 10,
                };
                let mut parts = rec.splitn(fields_before_path + 1, ' ');
                let _ = parts.next();
                let xy: Vec<char> = parts.next().unwrap_or("..").chars().collect();
                let path = parts.nth(fields_before_path - 2).unwrap_or("").to_string();
                let orig_path = if kind == b'2' {
                    it.next().map(String::from)
                } else {
                    None
                };
                let (x, y) = (
                    xy.first().copied().unwrap_or('.'),
                    xy.get(1).copied().unwrap_or('.'),
                );
                let conflicted = kind == b'u';
                st.entries.push(StatusEntry {
                    path,
                    orig_path,
                    index: x,
                    worktree: y,
                    staged: !conflicted && x != '.',
                    unstaged: !conflicted && y != '.',
                    untracked: false,
                    conflicted,
                });
            }
            b'?' => st.entries.push(StatusEntry {
                path: rec[2..].to_string(),
                orig_path: None,
                index: '?',
                worktree: '?',
                staged: false,
                unstaged: true,
                untracked: true,
                conflicted: false,
            }),
            _ => {}
        }
    }
    st
}

pub const LOG_FORMAT: &str = "--format=%H%x1f%h%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%D%x1f%s%x1e";

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Commit {
    pub sha: String,
    pub short: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    pub date: i64,
    pub refs: Vec<String>,
    pub subject: String,
}

pub fn parse_log(raw: &str) -> Vec<Commit> {
    raw.split('\x1e')
        .map(|r| r.trim_start_matches('\n'))
        .filter(|r| !r.is_empty())
        .filter_map(|r| {
            let p: Vec<&str> = r.splitn(8, '\x1f').collect();
            if p.len() < 8 {
                return None;
            }
            Some(Commit {
                sha: p[0].into(),
                short: p[1].into(),
                parents: p[2].split_whitespace().map(String::from).collect(),
                author: p[3].into(),
                email: p[4].into(),
                date: p[5].parse().unwrap_or(0),
                refs: p[6]
                    .split(", ")
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect(),
                subject: p[7].trim_end().into(),
            })
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    pub status: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitDetail {
    pub commit: Commit,
    pub body: String,
    pub files: Vec<FileChange>,
    pub stat: String,
}

/// Parse `--name-status -z --no-renames`.
pub fn parse_name_status(raw: &str) -> Vec<FileChange> {
    let parts: Vec<&str> = raw
        .trim_start_matches('\n')
        .split('\0')
        .filter(|s| !s.is_empty())
        .collect();
    parts
        .chunks(2)
        .filter(|&c| c.len() == 2)
        .map(|c| FileChange {
            status: c[0].trim().into(),
            path: c[1].into(),
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    pub name: String,
    pub full_ref: String,
    pub remote: bool,
    pub current: bool,
    pub sha: String,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub gone: bool,
    pub date: i64,
    pub subject: String,
}

pub fn parse_branches(raw: &str) -> Vec<Branch> {
    raw.lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.split('\x1f').collect();
            if p.len() < 8 || p[1].ends_with("/HEAD") {
                return None;
            }
            let track = p[5];
            let num = |key: &str| -> u32 {
                track
                    .split([',', '[', ']'])
                    .map(str::trim)
                    .find_map(|s| s.strip_prefix(key).map(|n| n.trim().parse().unwrap_or(0)))
                    .unwrap_or(0)
            };
            Some(Branch {
                current: p[0] == "*",
                full_ref: p[1].into(),
                remote: p[1].starts_with("refs/remotes/"),
                name: p[2].into(),
                sha: p[3].into(),
                upstream: (!p[4].is_empty()).then(|| p[4].to_string()),
                ahead: num("ahead "),
                behind: num("behind "),
                gone: track.contains("gone"),
                date: p[6].parse().unwrap_or(0),
                subject: p[7].into(),
            })
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Remote {
    pub name: String,
    pub fetch_url: String,
    pub push_url: String,
}

impl Remote {
    /// Extract `owner/repo` if this is a GitHub remote.
    pub fn github_slug(&self) -> Option<(String, String)> {
        github_slug(&self.fetch_url)
    }
}

/// Parse `owner/repo` out of GitHub HTTPS or SSH URLs.
pub fn github_slug(url: &str) -> Option<(String, String)> {
    let rest = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("http://github.com/"))
        .or_else(|| url.strip_prefix("git@github.com:"))
        .or_else(|| url.strip_prefix("ssh://git@github.com/"))
        .or_else(|| url.split_once("@github.com/").map(|(_, r)| r))?;
    let rest = rest.trim_end_matches('/').trim_end_matches(".git");
    let (o, r) = rest.split_once('/')?;
    (!o.is_empty() && !r.is_empty() && !r.contains('/')).then(|| (o.to_string(), r.to_string()))
}

pub fn parse_remotes(raw: &str) -> Vec<Remote> {
    let mut out: Vec<Remote> = Vec::new();
    for l in raw.lines() {
        let mut p = l.split_whitespace();
        let (Some(name), Some(url), Some(kind)) = (p.next(), p.next(), p.next()) else {
            continue;
        };
        let idx = match out.iter().position(|r| r.name == name) {
            Some(i) => i,
            None => {
                out.push(Remote {
                    name: name.into(),
                    fetch_url: String::new(),
                    push_url: String::new(),
                });
                out.len() - 1
            }
        };
        if kind == "(fetch)" {
            out[idx].fetch_url = url.into();
        } else {
            out[idx].push_url = url.into();
        }
    }
    out
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stash {
    pub index: usize,
    pub sha: String,
    pub date: i64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tag {
    pub name: String,
    pub target: String,
    pub annotated: bool,
    pub date: i64,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_v2() {
        let raw = "# branch.oid abc123\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\0\
1 M. N... 100644 100644 100644 aaa bbb src/a.rs\0\
1 .M N... 100644 100644 100644 aaa bbb with space.txt\0\
2 R. N... 100644 100644 100644 aaa bbb R100 new.rs\0old.rs\0\
u UU N... 100644 100644 100644 100644 a b c conflict.txt\0\
? untracked.md\0";
        let s = parse_status_v2(raw);
        assert_eq!(s.branch.as_deref(), Some("main"));
        assert_eq!(s.upstream.as_deref(), Some("origin/main"));
        assert_eq!((s.ahead, s.behind), (2, 1));
        assert!(s.diverged());
        assert_eq!(s.entries.len(), 5);
        assert!(s.entries[0].staged && !s.entries[0].unstaged);
        assert_eq!(s.entries[1].path, "with space.txt");
        assert!(s.entries[1].unstaged);
        assert_eq!(s.entries[2].path, "new.rs");
        assert_eq!(s.entries[2].orig_path.as_deref(), Some("old.rs"));
        assert!(s.entries[3].conflicted);
        assert!(s.entries[4].untracked);
    }

    #[test]
    fn status_initial_detached() {
        let s = parse_status_v2("# branch.oid (initial)\0# branch.head (detached)\0");
        assert!(s.initial && s.detached && s.is_clean());
    }

    #[test]
    fn log_parse() {
        let raw = "aaa\x1fa\x1fppp qqq\x1fAnn\x1fann@x\x1f1700000000\x1fHEAD -> main, origin/main\x1fMerge it\x1e\nbbb\x1fb\x1f\x1fBo\x1fb@x\x1f1600000000\x1f\x1fInitial\x1e\n";
        let c = parse_log(raw);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].parents.len(), 2);
        assert_eq!(c[0].refs, vec!["HEAD -> main", "origin/main"]);
        assert!(c[1].parents.is_empty() && c[1].refs.is_empty());
    }

    #[test]
    fn branches_parse() {
        let raw = "*\x1frefs/heads/main\x1fmain\x1fabc\x1forigin/main\x1f[ahead 3, behind 2]\x1f1700\x1fmsg\n \x1frefs/remotes/origin/HEAD\x1forigin/HEAD\x1fabc\x1f\x1f\x1f1\x1fx\n \x1frefs/remotes/origin/dev\x1forigin/dev\x1fdef\x1f\x1f\x1f1\x1fy\n";
        let b = parse_branches(raw);
        assert_eq!(b.len(), 2);
        assert!(b[0].current && !b[0].remote);
        assert_eq!((b[0].ahead, b[0].behind), (3, 2));
        assert!(b[1].remote);
    }

    #[test]
    fn remotes_and_slug() {
        let r = parse_remotes("origin\thttps://github.com/foo/bar.git (fetch)\norigin\thttps://github.com/foo/bar.git (push)\n");
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].github_slug(), Some(("foo".into(), "bar".into())));
        assert_eq!(
            github_slug("git@github.com:a/b.git"),
            Some(("a".into(), "b".into()))
        );
        assert_eq!(github_slug("https://gitlab.com/a/b"), None);
    }

    #[test]
    fn name_status() {
        let f = parse_name_status("\nM\0src/a.rs\0A\0b c.txt\0");
        assert_eq!(
            f,
            vec![
                FileChange {
                    status: "M".into(),
                    path: "src/a.rs".into()
                },
                FileChange {
                    status: "A".into(),
                    path: "b c.txt".into()
                }
            ]
        );
    }
}
