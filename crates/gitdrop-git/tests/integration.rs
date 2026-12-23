// SPDX-License-Identifier: Apache-2.0
//! Integration tests against throwaway repositories and a local bare remote.
//! Never touches real repositories.

use gitdrop_git::{health, ConflictSide, Git, PullMode};
use std::fs;
use std::path::Path;

fn repo(dir: &Path) -> Git {
    let g = Git::new(dir);
    g.init("main").unwrap();
    g.set_identity("Test User", "test@example.com", false)
        .unwrap();
    g.run(["config", "commit.gpgsign", "false"]).unwrap();
    g
}

fn write(dir: &Path, name: &str, body: &str) {
    fs::write(dir.join(name), body).unwrap();
}

#[test]
fn init_status_stage_commit_log() {
    let d = tempfile::tempdir().unwrap();
    let g = repo(d.path());
    assert!(g.is_repo());
    let st = g.status().unwrap();
    assert!(st.initial && st.is_clean());

    write(d.path(), "a.txt", "one\n");
    write(d.path(), "b c.txt", "two\n");
    let st = g.status().unwrap();
    assert_eq!(st.entries.len(), 2);
    assert!(st.entries.iter().all(|e| e.untracked));

    g.stage(&["a.txt".into()]).unwrap();
    let st = g.status().unwrap();
    assert!(st.entries.iter().any(|e| e.path == "a.txt" && e.staged));
    g.unstage(&["a.txt".into()]).unwrap(); // works before first commit
    g.stage_all().unwrap();
    let sha = g.commit("feat: initial", false).unwrap();
    assert_eq!(sha.len(), 40);
    assert!(g.status().unwrap().is_clean());

    write(d.path(), "a.txt", "one\nmore\n");
    let diff = g.diff_file("a.txt", false).unwrap();
    assert!(diff.contains("+more"));
    g.stage(&["a.txt".into()]).unwrap();
    assert!(g.diff_file("a.txt", true).unwrap().contains("+more"));
    g.unstage(&["a.txt".into()]).unwrap();
    g.discard(&["a.txt".into()]).unwrap();
    assert_eq!(
        fs::read_to_string(d.path().join("a.txt"))
            .unwrap()
            .replace("\r\n", "\n"),
        "one\n"
    );

    let log = g.log(10, 0, None, None).unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].subject, "feat: initial");
    let det = g.show(&log[0].sha).unwrap();
    assert_eq!(det.files.len(), 2);
    assert!(g.commit("  ", false).is_err());
}

#[test]
fn untracked_diff_is_synthesized() {
    let d = tempfile::tempdir().unwrap();
    let g = repo(d.path());
    write(d.path(), "new.txt", "x\ny\n");
    let diff = g.diff_file("new.txt", false).unwrap();
    assert!(diff.contains("+x") && diff.contains("+y"));
}

#[test]
fn branches_checkout_delete_safety() {
    let d = tempfile::tempdir().unwrap();
    let g = repo(d.path());
    write(d.path(), "f", "1");
    g.stage_all().unwrap();
    g.commit("c1", false).unwrap();
    assert!(g.create_branch("bad name", None, false).is_err());
    assert!(g.create_branch("-x", None, false).is_err());
    g.create_branch("feature/x", None, true).unwrap();
    assert_eq!(g.current_branch().as_deref(), Some("feature/x"));
    assert!(
        g.delete_branch("feature/x", false).is_err(),
        "cannot delete current"
    );
    write(d.path(), "g", "2");
    g.stage_all().unwrap();
    g.commit("c2", false).unwrap();
    g.checkout("main").unwrap();
    // Unmerged branch: safe delete refuses.
    assert!(g.delete_branch("feature/x", false).is_err());
    let out = g.merge("feature/x").unwrap();
    assert_eq!(out.code, 0);
    g.delete_branch("feature/x", false).unwrap();
    let b = g.branches().unwrap();
    assert_eq!(b.len(), 1);
    assert!(b[0].current);
}

#[test]
fn push_pull_divergence_with_bare_remote() {
    let root = tempfile::tempdir().unwrap();
    let bare = root.path().join("remote.git");
    fs::create_dir(&bare).unwrap();
    Git::new(&bare)
        .run(["init", "--bare", "-b", "main"])
        .unwrap();
    let url = bare.to_string_lossy().replace('\\', "/");

    let a_dir = root.path().join("a");
    fs::create_dir(&a_dir).unwrap();
    let a = repo(&a_dir);
    write(&a_dir, "f.txt", "base\n");
    a.stage_all().unwrap();
    a.commit("base", false).unwrap();
    a.add_remote("origin", &url).unwrap();
    assert!(a.add_remote("--upload-pack=x", &url).is_err());
    assert!(a.add_remote("evil", "ext::sh -c id").is_err());
    a.push("origin", "main", true).unwrap();
    let st = a.status().unwrap();
    assert_eq!(st.upstream.as_deref(), Some("origin/main"));
    assert_eq!(a.remote_branch_sha("origin", "main").unwrap(), a.head_oid());

    // Second clone
    let b_dir = root.path().join("b");
    Git::clone_repo(&url, &b_dir, None).unwrap();
    let b = Git::new(&b_dir);
    b.set_identity("B", "b@example.com", false).unwrap();
    b.run(["config", "commit.gpgsign", "false"]).unwrap();
    write(&b_dir, "b.txt", "from b\n");
    b.stage_all().unwrap();
    b.commit("from b", false).unwrap();
    b.push("origin", "main", false).unwrap();

    // a diverges
    write(&a_dir, "a.txt", "from a\n");
    a.stage_all().unwrap();
    a.commit("from a", false).unwrap();
    a.fetch(None).unwrap();
    let st = a.status().unwrap();
    assert!(st.diverged(), "{st:?}");
    // Push is rejected (no force); ff-only pull refuses.
    assert!(a.push("origin", "main", false).is_err());
    assert!(a.pull(PullMode::FastForwardOnly).is_err());
    a.pull(PullMode::Rebase).unwrap();
    a.push("origin", "main", false).unwrap();
    assert_eq!(a.status().unwrap().ahead, 0);

    // b is now behind; ff-only pull works.
    b.fetch(Some("origin")).unwrap();
    assert_eq!(b.status().unwrap().behind, 1);
    b.pull(PullMode::FastForwardOnly).unwrap();
    assert!(b_dir.join("a.txt").exists());

    // Clone refuses a non-empty destination.
    assert!(Git::clone_repo(&url, &b_dir, None).is_err());
}

#[test]
fn stash_and_tags() {
    let d = tempfile::tempdir().unwrap();
    let g = repo(d.path());
    write(d.path(), "f", "1");
    g.stage_all().unwrap();
    g.commit("c1", false).unwrap();
    write(d.path(), "f", "2");
    g.stash_push("wip", false).unwrap();
    assert!(g.status().unwrap().is_clean());
    let s = g.stashes().unwrap();
    assert_eq!(s.len(), 1);
    assert!(s[0].message.contains("wip"));
    g.stash_apply(0, true).unwrap();
    assert!(!g.status().unwrap().is_clean());
    assert!(g.stashes().unwrap().is_empty());

    g.create_tag("v0.1.0", Some("first"), None).unwrap();
    g.create_tag("light", None, None).unwrap();
    assert!(g.create_tag("bad tag", None, None).is_err());
    let t = g.tags().unwrap();
    assert_eq!(t.len(), 2);
    assert!(t.iter().any(|t| t.name == "v0.1.0" && t.annotated));
}

#[test]
fn conflict_detection_and_resolution() {
    let d = tempfile::tempdir().unwrap();
    let g = repo(d.path());
    write(d.path(), "c.txt", "base\n");
    g.stage_all().unwrap();
    g.commit("base", false).unwrap();
    g.create_branch("other", None, true).unwrap();
    write(d.path(), "c.txt", "theirs\n");
    g.stage_all().unwrap();
    g.commit("theirs", false).unwrap();
    g.checkout("main").unwrap();
    write(d.path(), "c.txt", "ours\n");
    g.stage_all().unwrap();
    g.commit("ours", false).unwrap();
    let out = g.merge("other").unwrap();
    assert_ne!(out.code, 0);
    let st = g.status().unwrap();
    assert!(st.merging);
    assert_eq!(st.conflicted().len(), 1);
    g.resolve_conflict("c.txt", ConflictSide::Theirs).unwrap();
    assert!(g.status().unwrap().conflicted().is_empty());
    g.commit("merge other", false).unwrap();
    assert_eq!(
        fs::read_to_string(d.path().join("c.txt")).unwrap().trim(),
        "theirs"
    );
}

#[test]
fn health_reports() {
    let d = tempfile::tempdir().unwrap();
    let r = health::diagnose(d.path());
    assert!(r.diagnostics.iter().any(|x| x.id == "not-repo"));
    let g = repo(d.path());
    write(d.path(), ".env", "SECRET=1");
    let r = health::diagnose(d.path());
    assert!(
        r.diagnostics.iter().any(|x| x.id == "sensitive-files"),
        "{:?}",
        r.diagnostics
    );
    assert!(r.diagnostics.iter().any(|x| x.id == "no-gitignore"));
    assert!(r.diagnostics.iter().any(|x| x.id == "no-remote"));
    assert!(r.score < 100);
    drop(g);
}

#[test]
fn detached_head() {
    let d = tempfile::tempdir().unwrap();
    let g = repo(d.path());
    write(d.path(), "f", "1");
    g.stage_all().unwrap();
    let sha = g.commit("c1", false).unwrap();
    g.run(["checkout", "--quiet", &sha]).unwrap();
    assert!(g.status().unwrap().detached);
    assert!(health::diagnose(d.path())
        .diagnostics
        .iter()
        .any(|x| x.id == "detached"));
}
