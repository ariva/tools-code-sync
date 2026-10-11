//! Shared helpers: a bare "remote" with one commit and a clone of it, all in a tempdir.
#![allow(dead_code)]
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

pub fn commit(dir: &Path, file: &str, text: &str) -> String {
    std::fs::write(dir.join(file), text).unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", file]);
    git(dir, &["rev-parse", "HEAD"])
}

/// Returns (bare remote path, "upstream" working clone used to push new commits).
pub fn remote(root: &Path) -> (PathBuf, PathBuf) {
    let bare = root.join("remote.git");
    git(
        root,
        &["init", "-q", "--bare", "-b", "main", bare.to_str().unwrap()],
    );
    let up = root.join("upstream");
    git(
        root,
        &["clone", "-q", bare.to_str().unwrap(), up.to_str().unwrap()],
    );
    git(&up, &["checkout", "-q", "-b", "main"]);
    commit(&up, "a.txt", "one");
    git(&up, &["push", "-q", "-u", "origin", "main"]);
    (bare, up)
}
