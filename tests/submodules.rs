//! `Repo::submodules`: `git submodule update --init --recursive` after a clone or a pull,
//! nothing after fetch-only, nothing when off. Its own test binary: the file:// submodule
//! needs `protocol.file.allow=always` in a config the spawned `git clone` reads (the
//! superproject's own config is not), so a throwaway global config goes into the environment.
mod common;
use code_sync::config::*;
use code_sync::sync::*;
use common::*;
use std::sync::{Mutex, mpsc};

fn run_all(ws: Workspace, mode: SyncMode) -> (Workspace, Vec<SyncEvent>, code_sync::history::Run) {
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
    let r = run(&m, plan, &o, &tx, &|_| OnDirty::Fetch).unwrap();
    drop(tx);
    (m.into_inner().unwrap(), rx.iter().collect(), r)
}

fn repo(ws: &Workspace) -> &Repo {
    ws.repos().next().unwrap()
}

fn done_msgs(ev: &[SyncEvent]) -> Vec<String> {
    ev.iter()
        .filter_map(|e| match e {
            SyncEvent::Done { msg, .. } => Some(msg.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn submodules_follow_the_superproject_when_enabled() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = tmp.path().join("gitconfig");
    std::fs::write(&cfg, "[protocol \"file\"]\n\tallow = always\n").unwrap();
    // SAFETY: set before any other thread of this process touches the environment; this
    // file holds the one test of its binary.
    unsafe { std::env::set_var("GIT_CONFIG_GLOBAL", &cfg) };

    let (bare, up) = remote(tmp.path());
    // a second remote becomes a submodule of the first
    let sub_bare = tmp.path().join("sub.git");
    git(
        tmp.path(),
        &[
            "init",
            "-q",
            "--bare",
            "-b",
            "main",
            sub_bare.to_str().unwrap(),
        ],
    );
    let sub_up = tmp.path().join("sub-upstream");
    git(
        tmp.path(),
        &[
            "clone",
            "-q",
            sub_bare.to_str().unwrap(),
            sub_up.to_str().unwrap(),
        ],
    );
    git(&sub_up, &["checkout", "-q", "-b", "main"]);
    commit(&sub_up, "s.txt", "sub one");
    git(&sub_up, &["push", "-q", "-u", "origin", "main"]);
    git(
        &up,
        &["submodule", "add", "-q", sub_bare.to_str().unwrap(), "sub"],
    );
    git(&up, &["commit", "-q", "-m", "add sub"]);
    git(&up, &["push", "-q"]);
    let bump_sub = |text: &str| {
        commit(&sub_up, "s.txt", text);
        git(&sub_up, &["push", "-q"]);
        git(&up.join("sub"), &["pull", "-q"]);
        git(&up, &["add", "sub"]);
        git(&up, &["commit", "-q", "-m", text]);
        git(&up, &["push", "-q"]);
    };
    let sub_file = |ws: &Workspace| {
        std::fs::read_to_string(ws.repo_dir(repo(ws)).join("sub/s.txt")).unwrap_or_default()
    };

    let root = tmp.path().join("ws");
    std::fs::create_dir_all(&root).unwrap();
    let mut ws = Workspace::create(&root, Format::Toml);
    ws.group_mut("local", Kind::Dir)
        .repos
        .push(Repo::new("repo", bare.to_str().unwrap(), "repo"));
    ws.save().unwrap();
    assert!(repo(&ws).submodules, "on by default");
    assert!(
        std::fs::read_to_string(&ws.file)
            .unwrap()
            .contains("submodules = true"),
        "always written"
    );

    // off: the clone leaves the submodule folder empty
    ws.find_repo_mut("repo").unwrap().submodules = false;
    let (ws, _, _) = run_all(ws, SyncMode::Pull);
    assert_eq!(repo(&ws).state, State::UpToDate);
    assert_eq!(sub_file(&ws), "", "submodules off: nothing checked out");

    // on: the next pull, with nothing new upstream, still initialises it
    let mut ws = ws;
    ws.find_repo_mut("repo").unwrap().submodules = true;
    let (ws, ev, _) = run_all(ws, SyncMode::Pull);
    assert_eq!(repo(&ws).state, State::UpToDate, "{:?}", repo(&ws).error);
    assert_eq!(sub_file(&ws), "sub one");
    assert_eq!(done_msgs(&ev), ["up to date; 1 submodule updated"]);

    // upstream moves the submodule pointer: the pull brings the new content
    bump_sub("sub two");
    let (ws, ev, run) = run_all(ws, SyncMode::Pull);
    assert_eq!(run.updated, 1);
    assert_eq!(sub_file(&ws), "sub two");
    assert_eq!(done_msgs(&ev), ["updated; 1 submodule updated"]);
    // nothing moved: no submodule note
    let (ws, ev, _) = run_all(ws, SyncMode::Pull);
    assert_eq!(done_msgs(&ev), ["up to date"]);

    // fetch mode: the branch is left alone, so are the submodules
    bump_sub("sub three");
    let (ws, _, _) = run_all(ws, SyncMode::Fetch);
    assert_eq!(repo(&ws).state, State::Behind);
    assert_eq!(sub_file(&ws), "sub two");

    // off again: the superproject pulls, the submodule stays where it was
    let mut ws = ws;
    ws.find_repo_mut("repo").unwrap().submodules = false;
    let (ws, _, run) = run_all(ws, SyncMode::Pull);
    assert_eq!((repo(&ws).state, run.updated), (State::UpToDate, 1));
    assert_eq!(sub_file(&ws), "sub two");

    // a fresh clone with submodules on: content in place at once
    let root2 = tmp.path().join("ws2");
    std::fs::create_dir_all(&root2).unwrap();
    let mut ws2 = Workspace::create(&root2, Format::Toml);
    ws2.group_mut("local", Kind::Dir)
        .repos
        .push(Repo::new("repo", bare.to_str().unwrap(), "repo"));
    let (ws2, ev, run) = run_all(ws2, SyncMode::Pull);
    assert_eq!((repo(&ws2).state, run.cloned), (State::UpToDate, 1));
    assert_eq!(sub_file(&ws2), "sub three");
    assert_eq!(done_msgs(&ev), ["cloned; 1 submodule updated"]);

    // a gitlink without a .gitmodules entry (a broken upstream): the pull stands, the repo is
    // `error` with the way out in the message; off, the next sync is clean again
    let sha = git(&sub_up, &["rev-parse", "HEAD"]);
    git(
        &up,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{sha},broken"),
        ],
    );
    git(&up, &["commit", "-q", "-m", "broken gitlink"]);
    git(&up, &["push", "-q"]);
    let (ws2, _, run) = run_all(ws2, SyncMode::Pull);
    assert_eq!((repo(&ws2).state, run.failed), (State::Error, 1));
    let err = repo(&ws2).error.clone().unwrap_or_default();
    assert!(
        err.starts_with("updated; submodules: ")
            && err.contains("broken")
            && err.ends_with("(set --submodules false to skip them)"),
        "{err}"
    );
    assert_eq!(
        repo(&ws2).update_hash.as_deref(),
        Some(git(&up, &["rev-parse", "HEAD"]).as_str()),
        "the pull itself is recorded"
    );
    let mut ws2 = ws2;
    ws2.find_repo_mut("repo").unwrap().submodules = false;
    let (ws2, ev, _) = run_all(ws2, SyncMode::Pull);
    assert_eq!(repo(&ws2).state, State::UpToDate);
    assert_eq!(done_msgs(&ev), ["up to date"]);
}
