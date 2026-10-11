mod common;
use code_sync::git::*;
use common::*;

#[test]
fn parse_status_porcelain() {
    let s = parse_status(
        "## main...origin/main [ahead 1, behind 2]\nM  staged.rs\n M unstaged.rs\nMM both.rs\n?? new.txt\n!! ignored\n",
    );
    assert_eq!(s.branch, "main");
    assert_eq!(s.upstream.as_deref(), Some("origin/main"));
    assert_eq!((s.ahead, s.behind), (1, 2));
    assert_eq!((s.staged, s.unstaged, s.untracked), (2, 2, 1));
    assert!(s.dirty());
    assert_eq!(s.dirty_label(), "+2 ~2 ?1");
    let s = parse_status("## feature\n");
    assert_eq!(s.branch, "feature");
    assert!(s.upstream.is_none() && !s.dirty());
    assert_eq!(s.dirty_label(), "clean");
    let s = parse_status("## HEAD (no branch)\n");
    assert_eq!(s.branch, "HEAD (no branch)");
    let s = parse_status("## No commits yet on main\n");
    assert_eq!(s.branch, "No commits yet on main");
}

#[test]
fn clone_status_fetch_pull_against_bare_remote() {
    let tmp = tempfile::tempdir().unwrap();
    let (bare, up) = remote(tmp.path());
    let dest = tmp.path().join("ws").join("owner").join("repo");
    clone(bare.to_str().unwrap(), &dest, 0, false).unwrap();
    assert!(is_repo(&dest));
    assert_eq!(head(&dest).unwrap(), git(&up, &["rev-parse", "HEAD"]));
    assert_eq!(remote_url(&dest).unwrap(), bare.to_str().unwrap());
    let st = status(&dest).unwrap();
    assert_eq!(st.branch, "main");
    assert!(!st.dirty());

    let new = commit(&up, "b.txt", "two");
    git(&up, &["push", "-q"]);
    fetch(&dest).unwrap();
    assert_eq!(upstream_head(&dest).unwrap(), new);
    assert_eq!(status(&dest).unwrap().behind, 1);
    assert!(matches!(pull_ff(&dest).unwrap(), Pull::Ok));
    assert_eq!(head(&dest).unwrap(), new);
    assert_eq!(
        log_range(&dest, &git(&up, &["rev-parse", "HEAD~1"]), &new),
        vec![format!("{} b.txt", &new[..7])]
    );

    // diverge: local commit + remote commit
    commit(&dest, "local.txt", "mine");
    commit(&up, "c.txt", "three");
    git(&up, &["push", "-q"]);
    fetch(&dest).unwrap();
    assert!(matches!(pull_ff(&dest).unwrap(), Pull::Diverged));

    // stash round trip
    std::fs::write(dest.join("a.txt"), "edited").unwrap();
    assert!(status(&dest).unwrap().dirty());
    stash_push(&dest).unwrap();
    assert!(!status(&dest).unwrap().dirty());
    stash_pop(&dest).unwrap();
    assert_eq!(
        std::fs::read_to_string(dest.join("a.txt")).unwrap(),
        "edited"
    );
}
