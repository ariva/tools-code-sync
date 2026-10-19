mod common;
use code_sync::config::*;
use code_sync::sync::*;
use common::*;
use std::sync::{Mutex, mpsc};

fn ws_with(root: &std::path::Path, bare: &std::path::Path) -> Workspace {
    let mut ws = Workspace::create(root, Format::Json);
    let g = ws.group_mut("local", Kind::Dir);
    g.repos
        .push(Repo::new("repo", bare.to_str().unwrap(), "repo"));
    ws.save().unwrap();
    ws
}

fn run_all(
    ws: Workspace,
    mode: SyncMode,
    ask: OnDirty,
) -> (Workspace, Vec<SyncEvent>, code_sync::history::Run) {
    let sel = select(&ws, &[], false);
    let plan = plan(&ws, &sel, mode);
    let o = RunOpts {
        mode,
        concurrency: 2,
        clone: CloneOpts::default(),
        default_auth: Auth::Https,
    };
    let (tx, rx) = mpsc::channel();
    let m = Mutex::new(ws);
    let r = run(&m, plan, &o, &tx, &move |_| ask).unwrap();
    drop(tx);
    (m.into_inner().unwrap(), rx.iter().collect(), r)
}

fn repo(ws: &Workspace) -> &Repo {
    ws.repos().next().unwrap()
}

#[test]
fn missing_clones_then_ff_then_dirty_fetch_keeps_branch() {
    let tmp = tempfile::tempdir().unwrap();
    let (bare, up) = remote(tmp.path());
    let root = tmp.path().join("ws");
    std::fs::create_dir_all(&root).unwrap();
    let ws = ws_with(&root, &bare);

    // 1. not on disk -> clone
    let sel = select(&ws, &[], false);
    let p = plan(&ws, &sel, SyncMode::Pull);
    assert_eq!(
        (p[0].action.clone(), p[0].reason.as_str()),
        (Action::Clone, "new")
    );
    let (ws, ev, run) = run_all(ws, SyncMode::Pull, OnDirty::Fetch);
    assert_eq!(repo(&ws).state, State::UpToDate);
    assert_eq!(
        repo(&ws).update_hash.as_deref(),
        Some(git(&up, &["rev-parse", "HEAD"]).as_str())
    );
    assert_eq!(run.cloned, 1);
    assert!(matches!(ev.last(), Some(SyncEvent::Finished(_))));
    assert!(ws.data.last_synced.is_some());
    assert_eq!(code_sync::history::read(&ws.history_file()).len(), 1);
    // saved to disk
    let on_disk = Workspace::load(&ws.file).unwrap();
    assert_eq!(repo(&on_disk).state, State::UpToDate);

    // 2. upstream moves, clean clone -> pull ff
    let new = commit(&up, "b.txt", "two");
    git(&up, &["push", "-q"]);
    let (ws, _, run) = run_all(ws, SyncMode::Pull, OnDirty::Fetch);
    assert_eq!(repo(&ws).update_hash.as_deref(), Some(new.as_str()));
    assert_eq!(run.updated, 1);

    // 3. fetch mode: upstream moves, branch stays, state needs-update
    let newer = commit(&up, "c.txt", "three");
    git(&up, &["push", "-q"]);
    let (ws, _, _) = run_all(ws, SyncMode::Fetch, OnDirty::Fetch);
    assert_eq!(repo(&ws).state, State::Behind);
    assert_eq!(
        repo(&ws).update_hash.as_deref(),
        Some(new.as_str()),
        "branch not moved"
    );
    assert_eq!(
        code_sync::git::upstream_head(&ws.repo_dir(repo(&ws))).unwrap(),
        newer
    );

    // 4. dirty + undecided -> ask -> fetch: branch untouched, answer stored
    let dir = ws.repo_dir(repo(&ws));
    std::fs::write(dir.join("a.txt"), "local edit").unwrap();
    let sel = select(&ws, &[], false);
    let p = plan(&ws, &sel, SyncMode::Pull);
    assert_eq!(p[0].action, Action::AskDirty);
    assert!(p[0].dirty);
    let (ws, _, _) = run_all(ws, SyncMode::Pull, OnDirty::Fetch);
    assert_eq!(repo(&ws).on_dirty, Some(OnDirty::Fetch));
    assert_eq!(repo(&ws).state, State::Behind);
    assert_eq!(repo(&ws).update_hash.as_deref(), Some(new.as_str()));
    assert_eq!(
        std::fs::read_to_string(dir.join("a.txt")).unwrap(),
        "local edit"
    );

    // 5. stash: pulls and restores the edit
    let mut ws = ws;
    ws.find_repo_mut("repo").unwrap().on_dirty = Some(OnDirty::Stash);
    let sel = select(&ws, &[], false);
    assert_eq!(plan(&ws, &sel, SyncMode::Pull)[0].action, Action::Stash);
    let (ws, _, _) = run_all(ws, SyncMode::Pull, OnDirty::Fetch);
    assert_eq!(repo(&ws).state, State::UpToDate);
    assert_eq!(repo(&ws).update_hash.as_deref(), Some(newer.as_str()));
    assert_eq!(
        std::fs::read_to_string(dir.join("a.txt")).unwrap(),
        "local edit"
    );

    // 6. skip: nothing touched
    let mut ws = ws;
    ws.find_repo_mut("repo").unwrap().on_dirty = Some(OnDirty::Skip);
    let before = repo(&ws).updated_at.clone();
    let (ws, _, run) = run_all(ws, SyncMode::Pull, OnDirty::Fetch);
    assert_eq!(
        repo(&ws).state,
        State::UpToDate,
        "relation untouched by a skip"
    );
    assert!(repo(&ws).dirty, "the tree is the other axis");
    assert_eq!(repo(&ws).updated_at, before);
    assert_eq!(run.skipped, 1);

    // 7. committed locally, not pushed: `ahead` in both modes, the branch untouched
    let mut ws = ws;
    ws.find_repo_mut("repo").unwrap().on_dirty = None;
    let local = commit(&dir, "a.txt", "local edit");
    let (ws, events, run) = run_all(ws, SyncMode::Pull, OnDirty::Fetch);
    assert_eq!(repo(&ws).state, State::Ahead);
    assert_eq!(repo(&ws).update_hash.as_deref(), Some(local.as_str()));
    assert_eq!(run.updated, 1, "the stored hash moved (the local commit)");
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SyncEvent::Done { msg, .. } if msg.contains("1 commits to push"))),
        "{events:?}"
    );
    let (ws, _, _) = run_all(ws, SyncMode::Fetch, OnDirty::Fetch);
    assert_eq!(repo(&ws).state, State::Ahead);
    assert_eq!(
        live_state(State::UpToDate, code_sync::git::status(&dir).ok().as_ref()),
        State::Ahead
    );

    // 7. diverged: local commit vs remote commit, ff refused
    git(&dir, &["stash", "-q"]);
    commit(&dir, "mine.txt", "x");
    commit(&up, "d.txt", "four");
    git(&up, &["push", "-q"]);
    let (ws, _, _) = run_all(ws, SyncMode::Pull, OnDirty::Fetch);
    assert_eq!(repo(&ws).state, State::Diverged);

    // 8. sync=false excluded unless --all or named
    let mut ws = ws;
    ws.find_repo_mut("repo").unwrap().sync = false;
    assert!(select(&ws, &[], false).is_empty());
    assert_eq!(select(&ws, &[], true).len(), 1);
    assert_eq!(select(&ws, &["repo".into()], false).len(), 1);
}

#[test]
fn clone_failure_is_error_state_not_abort() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("ws");
    std::fs::create_dir_all(&root).unwrap();
    let mut ws = Workspace::create(&root, Format::Json);
    let g = ws.group_mut("local", Kind::Dir);
    g.repos.push(Repo::new(
        "bad",
        tmp.path().join("does-not-exist.git").to_str().unwrap(),
        "bad",
    ));
    ws.save().unwrap();
    let (ws, _, run) = run_all(ws, SyncMode::Pull, OnDirty::Fetch);
    assert_eq!(repo(&ws).state, State::Error);
    assert!(repo(&ws).error.is_some());
    assert_eq!(run.failed, 1);
}

#[test]
fn push_only_repos_ahead_and_not_behind() {
    let tmp = tempfile::tempdir().unwrap();
    let (bare, up) = remote(tmp.path());
    let root = tmp.path().join("ws");
    let ws = ws_with(&root, &bare);
    let (ws, _, _) = run_all(ws, SyncMode::Pull, OnDirty::Fetch);
    let dir = ws.repo_dir(repo(&ws));

    let sel = select(&ws, &[], false);
    let p = push_plan(&ws, &sel, true);
    assert_eq!(p[0].skip.as_deref(), Some("nothing to push"));

    let local = commit(&dir, "mine.txt", "local work");
    let p = push_plan(&ws, &sel, true);
    assert_eq!((p[0].ahead, p[0].skip.as_deref()), (1, None));
    let (tx, rx) = mpsc::channel();
    let r = push(&ws, &p, &tx);
    drop(tx);
    assert_eq!((r.updated, r.failed, r.skipped), (1, 0, 0));
    assert_eq!(git(&bare, &["rev-parse", "HEAD"]), local);
    assert!(
        rx.iter()
            .any(|e| matches!(e, SyncEvent::Done { msg, .. } if msg == "pushed 1 commits"))
    );

    // upstream moved on: behind -> skipped, nothing pushed
    git(&up, &["pull", "-q", "--ff-only"]);
    let newer = commit(&up, "theirs.txt", "x");
    git(&up, &["push", "-q"]);
    commit(&dir, "mine2.txt", "more");
    let p = push_plan(&ws, &sel, true);
    assert_eq!(p[0].skip.as_deref(), Some("behind by 1: sync first"));
    let (tx, _rx) = mpsc::channel();
    let r = push(&ws, &p, &tx);
    assert_eq!((r.updated, r.skipped), (0, 1));
    assert_eq!(git(&bare, &["rev-parse", "HEAD"]), newer);
}

#[test]
fn remove_drops_entries_and_deletes_only_clean_clones() {
    let tmp = tempfile::tempdir().unwrap();
    let (bare, _up) = remote(tmp.path());
    let root = tmp.path().join("ws");
    let mut ws = ws_with(&root, &bare);
    ws.group_mut("https://github.com/x/never", Kind::Single)
        .repos
        .push(Repo::new("never", "https://github.com/x/never", "x/never"));
    let (mut ws, _, _) = run_all(ws, SyncMode::Pull, OnDirty::Fetch);
    let dir = ws.repo_dir(repo(&ws));

    // dirty clone: skipped whole, entry and folder stay; the never-cloned one just goes
    std::fs::write(dir.join("a.txt"), "edit").unwrap();
    let sel: Vec<&Repo> = ws.repos().collect();
    let p = remove_plan(&ws, &sel, true);
    assert_eq!(p[0].skip.as_deref(), Some("local changes ~1"));
    assert_eq!((p[1].delete, p[1].skip.as_deref()), (false, None));
    assert_eq!(remove(&mut ws, &p).unwrap(), (1, 0));
    assert_eq!(ws.repo_count(), 1);
    assert_eq!(ws.data.groups.len(), 1, "emptied single group dropped");
    assert!(
        ws.data.groups[0].removed.is_empty(),
        "skipped repo not remembered"
    );
    assert!(dir.is_dir());

    // ahead: skipped; clean: deleted
    git(&dir, &["checkout", "-q", "--", "a.txt"]);
    commit(&dir, "b.txt", "local");
    let sel: Vec<&Repo> = ws.repos().collect();
    let p = remove_plan(&ws, &sel, true);
    assert_eq!(p[0].skip.as_deref(), Some("ahead by 1: push first"));
    git(&dir, &["reset", "-q", "--hard", "origin/main"]);
    let p = remove_plan(&ws, &sel, true);
    assert!(p[0].delete);
    assert_eq!(remove(&mut ws, &p).unwrap(), (1, 1));
    assert!(!dir.exists());
    assert_eq!(ws.repo_count(), 0);
    let back = Workspace::load(&ws.file).unwrap();
    assert_eq!(back.repo_count(), 0);
    assert_eq!(back.data.groups[0].removed, vec!["repo"]);
}

#[test]
fn move_renames_folder_and_updates_path() {
    let tmp = tempfile::tempdir().unwrap();
    let (bare, _up) = remote(tmp.path());
    let root = tmp.path().join("ws");
    let ws = ws_with(&root, &bare);
    let (mut ws, _, _) = run_all(ws, SyncMode::Pull, OnDirty::Fetch);
    // added after the sync, so it is in the file but not on disk
    ws.group_mut("local", Kind::Dir).repos.push(Repo::new(
        "later",
        &bare.to_string_lossy(),
        "x/later",
    ));
    std::fs::write(root.join("repo/dirty.txt"), "keep me").unwrap();

    let sel: Vec<&Repo> = ws.repos().collect();
    let p = move_plan(&ws, None, &sel, Some("adobe/"), None);
    assert_eq!(
        (p[0].to.as_str(), p[1].to.as_str()),
        ("adobe/repo", "adobe/later")
    );
    assert_eq!(move_repos(&mut ws, None, &p).unwrap(), 2);
    assert!(
        root.join("adobe/repo/dirty.txt").is_file(),
        "dirty tree moved intact"
    );
    assert!(!root.join("repo").exists());
    assert!(!root.join("adobe/later").exists(), "not cloned: entry only");
    let back = Workspace::load(&ws.file).unwrap();
    let paths: Vec<&str> = back.repos().map(|r| r.path.as_str()).collect();
    assert_eq!(paths, vec!["adobe/repo", "adobe/later"]);

    // exact target, and the skips
    let sel: Vec<&Repo> = back.repos().collect();
    let p = move_plan(&back, None, &sel[..1], None, Some("exact/here"));
    assert_eq!(p[0].to, "exact/here");
    std::fs::create_dir_all(root.join("taken/repo")).unwrap();
    let p = move_plan(&back, None, &sel, Some("taken"), None);
    assert_eq!(p[0].skip.as_deref(), Some("target exists: taken/repo"));
    let p = move_plan(&back, None, &sel, Some("adobe"), None);
    assert_eq!(p[0].skip.as_deref(), Some("already at adobe/repo"));
    // outside the root: stored absolute
    let p = move_plan(&back, None, &sel[..1], Some("../elsewhere"), None);
    assert_eq!(p[0].to, tmp.path().join("elsewhere/repo").to_string_lossy());
}

#[test]
fn move_into_another_workspace_carries_the_entry() {
    let tmp = tempfile::tempdir().unwrap();
    let (bare, _up) = remote(tmp.path());
    let root = tmp.path().join("ws");
    let ws = ws_with(&root, &bare);
    let (mut ws, _, _) = run_all(ws, SyncMode::Pull, OnDirty::Fetch);
    ws.repos_mut().next().unwrap().on_dirty = Some(OnDirty::Stash);
    let other_root = tmp.path().join("other");
    std::fs::create_dir_all(&other_root).unwrap();
    let mut other = Workspace::create(&other_root, Format::Toml);
    other.save().unwrap();

    let sel: Vec<&Repo> = ws.repos().collect();
    let p = move_plan(&ws, Some(&other), &sel, Some("tools"), None);
    assert_eq!(
        (p[0].to.as_str(), p[0].skip.as_deref()),
        ("tools/repo", None)
    );
    assert_eq!(move_repos(&mut ws, Some(&mut other), &p).unwrap(), 1);
    assert!(other_root.join("tools/repo/.git").exists());
    assert!(!root.join("repo").exists());
    let src = Workspace::load(&ws.file).unwrap();
    assert_eq!(src.repo_count(), 0);
    assert_eq!(src.data.groups[0].removed, vec!["repo"]);
    let dst = Workspace::load(&other.file).unwrap();
    let r = dst.repos().next().unwrap();
    assert_eq!(
        (r.path.as_str(), r.on_dirty),
        ("tools/repo", Some(OnDirty::Stash))
    );
    assert_eq!(dst.data.groups[0].kind, Kind::Single);
    assert_eq!(dst.data.groups[0].url, r.url);

    // a clone that already sits under the other root, recorded by its absolute path: the
    // target is the folder itself, so the entry moves and nothing is renamed or skipped
    // (the CLI prints `folder: stays, entry moves` on that plan)
    let mut src = Workspace::load(&ws.file).unwrap();
    let there = other_root.join("extra/repo");
    git(
        tmp.path(),
        &[
            "clone",
            "-q",
            bare.to_str().unwrap(),
            there.to_str().unwrap(),
        ],
    );
    src.group_mut("local", Kind::Dir).repos.push(Repo::new(
        "repo",
        &bare.to_string_lossy(),
        &there.to_string_lossy(),
    ));
    let sel: Vec<&Repo> = src.repos().collect();
    let p = move_plan(&src, Some(&other), &sel, Some("extra"), None);
    assert_eq!(
        (p[0].to.as_str(), p[0].skip.as_deref()),
        ("extra/repo", None),
        "{p:?}"
    );
    assert_eq!(move_repos(&mut src, Some(&mut other), &p).unwrap(), 1);
    assert!(there.join(".git").exists(), "folder untouched");
    assert_eq!(Workspace::load(&src.file).unwrap().repo_count(), 0);
    // the destination already tracks that path: skipped, so no duplicate entry
    src.group_mut("local", Kind::Dir).repos.push(Repo::new(
        "repo",
        &bare.to_string_lossy(),
        &other_root.join("tools/repo").to_string_lossy(),
    ));
    let sel: Vec<&Repo> = src.repos().collect();
    let p = move_plan(&src, Some(&other), &sel, Some("tools"), None);
    assert_eq!(
        p[0].skip.as_deref(),
        Some("target exists: tools/repo (an entry of workspace other)"),
        "{p:?}"
    );
    // in one workspace the same path is a no-op, reported as such
    let p = move_plan(
        &other,
        None,
        &other.repos().collect::<Vec<_>>(),
        Some("tools"),
        None,
    );
    assert_eq!(p[0].skip.as_deref(), Some("already at tools/repo"));
}
