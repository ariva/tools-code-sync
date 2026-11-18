//! Plan then act: decide per repo (clone / pull / fetch / stash / skip), then run
//! the plan on N threads. Never prints: progress goes out as `SyncEvent`s.

use anyhow::{Context, Result};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Mutex;
use std::sync::mpsc::Sender;
use std::time::Instant;

use crate::config::{
    Auth, CloneOpts, Kind, OnDirty, Opts, Order, Repo, State, SyncMode, Workspace,
};
use crate::git;
use crate::history::Run;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Clone,
    Pull,
    Fetch,
    Stash,
    /// Dirty and `on_dirty` not decided yet: ask, store, then act.
    AskDirty,
    Skip,
}

impl Action {
    pub fn name(&self) -> &'static str {
        match self {
            Action::Clone => "clone",
            Action::Pull => "pull",
            Action::Fetch => "fetch",
            Action::Stash => "stash",
            Action::AskDirty => "ask",
            Action::Skip => "skip",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Planned {
    pub name: String,
    /// Unique key inside the workspace.
    pub path: String,
    pub action: Action,
    pub reason: String,
    pub dirty: bool,
}

#[derive(Debug, Clone)]
pub struct RunOpts {
    pub mode: SyncMode,
    pub concurrency: usize,
    pub clone: CloneOpts,
    pub default_auth: Auth,
}

impl RunOpts {
    pub fn from_opts(o: &Opts, mode: SyncMode) -> RunOpts {
        RunOpts {
            mode,
            concurrency: o.concurrency(),
            clone: o.clone_opts(),
            default_auth: o.auth(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum SyncEvent {
    Started(String),
    Done {
        name: String,
        state: State,
        old_hash: Option<String>,
        hash: Option<String>,
        msg: String,
    },
    Finished(Run),
}

/// Which repos a `sync` invocation covers.
/// Repos to work on: every word resolved by name, then nickname, then path (unknown words are
/// simply not matched; callers check with `resolve_repos`); no words = the `sync: true` ones.
/// In the default `list` order (the `no.` column), so the queue, the CLI lines and the popup
/// rows follow the numbers; workers may still finish out of order.
pub fn select<'a>(ws: &'a Workspace, names: &[String], all: bool) -> Vec<&'a Repo> {
    let keys: Vec<String> = ws.resolve_repos(names).unwrap_or_default();
    let mut v: Vec<&Repo> = ws
        .repos()
        .filter(|r| {
            if names.is_empty() {
                all || r.sync
            } else {
                keys.contains(&r.path)
            }
        })
        .collect();
    Order::Group.sort(&mut v);
    v
}

pub fn plan(ws: &Workspace, repos: &[&Repo], mode: SyncMode) -> Vec<Planned> {
    repos
        .iter()
        .map(|r| {
            let dir = ws.repo_dir(r);
            if !git::is_repo(&dir) {
                let reason = if r.update_hash.is_some() {
                    "missing"
                } else {
                    "new"
                };
                return Planned {
                    name: r.name.clone(),
                    path: r.path.clone(),
                    action: Action::Clone,
                    reason: reason.into(),
                    dirty: false,
                };
            }
            let dirty = git::status(&dir).map(|s| s.dirty()).unwrap_or(false);
            let (action, reason) = match (dirty, r.on_dirty, mode) {
                (false, _, SyncMode::Pull) => (Action::Pull, "clean"),
                (false, _, SyncMode::Fetch) => (Action::Fetch, "fetch mode"),
                (true, None, _) => (Action::AskDirty, "dirty, on_dirty undecided"),
                (true, Some(OnDirty::Fetch), _) => (Action::Fetch, "dirty, fetch only"),
                (true, Some(OnDirty::Stash), _) => (Action::Stash, "dirty, stash"),
                (true, Some(OnDirty::Skip), _) => (Action::Skip, "dirty, skip"),
            };
            Planned {
                name: r.name.clone(),
                path: r.path.clone(),
                action,
                reason: reason.into(),
                dirty,
            }
        })
        .collect()
}

struct Outcome {
    state: State,
    hash: Option<String>,
    msg: String,
    error: Option<String>,
    touched: bool,
}

fn outcome(state: State, hash: Option<String>, msg: &str) -> Outcome {
    Outcome {
        state,
        hash,
        msg: msg.into(),
        error: None,
        touched: true,
    }
}

fn failed(e: anyhow::Error) -> Outcome {
    let m = e.to_string();
    Outcome {
        state: State::Error,
        hash: None,
        msg: m.clone(),
        error: Some(m),
        touched: true,
    }
}

fn clone_url(r: &Repo, default_auth: Auth) -> String {
    match (r.auth.unwrap_or(default_auth), &r.ssh_url) {
        (Auth::Ssh, Some(s)) => s.clone(),
        _ => r.url.clone(),
    }
}

/// After a clone or a pull moved the tree: bring the submodules to the commits the
/// superproject now records (`Repo::submodules`). The message counts the ones that moved;
/// a refusal (no access, bad url) turns the outcome into `error`, the hash kept because the
/// branch itself did move.
fn with_submodules(enabled: bool, dir: &Path, mut out: Outcome) -> Outcome {
    if !enabled {
        return out;
    }
    match git::submodule_update(dir) {
        Ok(0) => out,
        Ok(1) => {
            out.msg += "; 1 submodule updated";
            out
        }
        Ok(n) => {
            out.msg += &format!("; {n} submodules updated");
            out
        }
        Err(e) => {
            let m = format!(
                "{}; submodules: {e} (set --submodules false to skip them)",
                out.msg
            );
            Outcome {
                state: State::Error,
                hash: out.hash,
                msg: m.clone(),
                error: Some(m),
                touched: true,
            }
        }
    }
}

fn pull(dir: &Path, old: Option<&str>, submodules: bool) -> Outcome {
    if let Err(e) = git::fetch(dir) {
        return failed(e);
    }
    match git::pull_ff(dir) {
        Ok(git::Pull::Ok) => match git::head(dir) {
            Ok(h) => {
                let msg = if Some(h.as_str()) == old {
                    "up to date"
                } else {
                    "updated"
                };
                let out = match git::status(dir).map(|s| s.ahead).unwrap_or(0) {
                    0 => outcome(State::UpToDate, Some(h), msg),
                    n => {
                        let mut o = outcome(State::Ahead, Some(h), msg);
                        o.msg = format!("{msg}; {n} commits to push");
                        o
                    }
                };
                with_submodules(submodules, dir, out)
            }
            Err(e) => failed(e),
        },
        Ok(git::Pull::Diverged) => outcome(
            State::Diverged,
            git::head(dir).ok(),
            "diverged: local and upstream both moved",
        ),
        Err(e) => failed(e),
    }
}

fn fetch_only(dir: &Path, dirty: bool) -> Outcome {
    if let Err(e) = git::fetch(dir) {
        return failed(e);
    }
    let head = match git::head(dir) {
        Ok(h) => h,
        Err(e) => return failed(e),
    };
    // behind: upstream moved, the branch is left alone; else the tree, then local commits
    let st = git::status(dir).unwrap_or_default();
    let behind = st.behind > 0
        || (st.upstream.is_none() && git::upstream_head(dir).is_some_and(|u| u != head));
    match (behind, dirty, st.ahead) {
        (true, _, _) => outcome(
            State::Behind,
            Some(head),
            "fetched; upstream ahead, branch untouched",
        ),
        (false, true, n) => outcome(
            if n > 0 { State::Ahead } else { State::UpToDate },
            Some(head),
            "fetched; local changes, nothing to pull",
        ),
        (false, false, 0) => outcome(State::UpToDate, Some(head), "up to date"),
        (false, false, n) => {
            let mut o = outcome(State::Ahead, Some(head), "up to date");
            o.msg = format!("up to date; {n} commits to push");
            o
        }
    }
}

fn stash_pull(dir: &Path, old: Option<&str>, submodules: bool) -> Outcome {
    if let Err(e) = git::stash_push(dir) {
        return failed(e);
    }
    let mut out = pull(dir, old, submodules);
    if let Err(e) = git::stash_pop(dir) {
        let m = format!("stash pop failed, stash kept: {e}");
        out = Outcome {
            state: State::Error,
            hash: out.hash,
            msg: m.clone(),
            error: Some(m),
            touched: true,
        };
    } else if matches!(out.state, State::UpToDate | State::Ahead) {
        out.msg += ", stash restored";
    }
    out
}

fn execute(
    p: &Planned,
    r: &Repo,
    dir: &Path,
    o: &RunOpts,
    ask: &(dyn Fn(&str) -> OnDirty + Sync),
) -> (Outcome, Option<OnDirty>) {
    let old = r.update_hash.as_deref();
    let mut decided = None;
    let action = match p.action {
        Action::AskDirty => {
            let d = ask(&r.name);
            decided = Some(d);
            match d {
                OnDirty::Fetch => Action::Fetch,
                OnDirty::Stash => Action::Stash,
                OnDirty::Skip => Action::Skip,
            }
        }
        ref a => a.clone(),
    };
    let out = match action {
        Action::Clone => match git::clone(&clone_url(r, o.default_auth), dir, o.clone.depth) {
            Ok(()) => with_submodules(
                r.submodules,
                dir,
                outcome(State::UpToDate, git::head(dir).ok(), "cloned"),
            ),
            Err(e) => failed(e),
        },
        Action::Pull => pull(dir, old, r.submodules),
        Action::Fetch => fetch_only(dir, p.dirty),
        Action::Stash => stash_pull(dir, old, r.submodules),
        Action::Skip => Outcome {
            state: r.state, // nothing looked at: the relation stays as last recorded
            hash: None,
            msg: "skipped: local changes".into(),
            error: None,
            touched: false,
        },
        Action::AskDirty => unreachable!(),
    };
    (out, decided)
}

/// Run the plan with `o.concurrency` threads. The workspace file is saved after every
/// repo so Ctrl-C keeps progress. `ask` answers the dirty question for repos planned
/// `AskDirty` (CLI: inquire prompt; TUI: popup round trip).
pub fn run(
    ws: &Mutex<Workspace>,
    plan: Vec<Planned>,
    o: &RunOpts,
    tx: &Sender<SyncEvent>,
    ask: &(dyn Fn(&str) -> OnDirty + Sync),
) -> Result<Run> {
    let started = Instant::now();
    let started_at = crate::now();
    let total = plan.len();
    let queue = Mutex::new(VecDeque::from(plan));
    let counts = Mutex::new(Run {
        started_at: started_at.clone(),
        total,
        ..Run::default()
    });
    let workers = o.concurrency.min(total.max(1));
    let token = crate::github::token();
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let Some(p) = queue.lock().unwrap().pop_front() else {
                        break;
                    };
                    let (repo, dir) = {
                        let w = ws.lock().unwrap();
                        let Some(r) = w.repos().find(|r| r.path == p.path) else {
                            continue;
                        };
                        (r.clone(), w.repo_dir(r))
                    };
                    let _ = tx.send(SyncEvent::Started(p.name.clone()));
                    let (out, decided) = execute(&p, &repo, &dir, o, ask);
                    // what GitHub says now (archived, fork, last push, default branch), outside the lock
                    let meta = if out.touched {
                        crate::github::meta(&repo.url, token.as_deref())
                    } else {
                        None
                    };
                    let mut w = ws.lock().unwrap();
                    if let Some(r) = w.find_repo_mut(&p.path) {
                        if let Some(d) = decided {
                            r.on_dirty = Some(d);
                        }
                        if let Some(a) = &meta {
                            r.apply_meta(a);
                        }
                        r.state = out.state;
                        r.dirty = p.dirty; // the tree as seen when the plan was made
                        r.error = out.error.clone();
                        if out.touched {
                            r.updated_at = Some(crate::now());
                            if out.hash.is_some() {
                                r.update_hash = out.hash.clone();
                                r.committed_at = git::last_commit(&dir).map(|c| c.date);
                            }
                        }
                    }
                    let _ = w.save();
                    drop(w);
                    let mut c = counts.lock().unwrap();
                    match (&p.action, out.state) {
                        (_, State::Error) => c.failed += 1,
                        (Action::Clone, _) => c.cloned += 1,
                        (Action::Skip, _) | (Action::AskDirty, _) if !out.touched => c.skipped += 1,
                        _ if out.hash.is_some() && out.hash != repo.update_hash => c.updated += 1,
                        _ => {}
                    }
                    drop(c);
                    let _ = tx.send(SyncEvent::Done {
                        name: p.name.clone(),
                        state: out.state,
                        old_hash: repo.update_hash.clone(),
                        hash: out.hash.clone(),
                        msg: out.msg.clone(),
                    });
                }
            });
        }
    });
    let mut run = counts.into_inner().unwrap();
    run.duration_ms = started.elapsed().as_millis() as u64;
    let mut w = ws.lock().unwrap();
    w.data.last_synced = Some(crate::now());
    w.save()?;
    crate::history::append(&w.history_file(), run.clone())?;
    w.log(
        "sync",
        &format!(
            "{} repos: {} updated, {} cloned, {} failed, {} skipped ({} ms)",
            run.total, run.updated, run.cloned, run.failed, run.skipped, run.duration_ms
        ),
    );
    let _ = tx.send(SyncEvent::Finished(run.clone()));
    Ok(run)
}

/// The relation to upstream right now, from a fresh `git status`, against the stored state:
/// `gone` stays (the owner no longer lists it, whatever the clone looks like); not on disk is
/// `new` if never cloned, else `missing`; on disk the counts decide: diverged, behind, ahead,
/// else up to date. The working tree is the other axis (`Status::dirty()`), not a state.
/// `status` shows this; `list` shows the stored state.
pub fn live_state(stored: State, st: Option<&git::Status>) -> State {
    match (stored, st) {
        (State::Gone, _) => State::Gone,
        (State::New, None) => State::New,
        (_, None) => State::Missing,
        (_, Some(s)) if s.ahead > 0 && s.behind > 0 => State::Diverged,
        (_, Some(s)) if s.behind > 0 => State::Behind,
        (_, Some(s)) if s.ahead > 0 => State::Ahead,
        _ => State::UpToDate,
    }
}

/// One repo in a push plan; `skip` says why it is left alone.
#[derive(Debug, Clone, serde::Serialize)]
pub struct PushPlanned {
    pub name: String,
    pub path: String,
    pub ahead: u32,
    pub skip: Option<String>,
}

/// Which repos have commits to push. Only committed work on a branch that is
/// ahead of (and not behind) its upstream qualifies; the working tree is not looked at.
pub fn push_plan(ws: &Workspace, repos: &[&Repo], fetch: bool) -> Vec<PushPlanned> {
    repos
        .iter()
        .map(|r| {
            let dir = ws.repo_dir(r);
            let mut p = PushPlanned {
                name: r.name.clone(),
                path: r.path.clone(),
                ahead: 0,
                skip: None,
            };
            if !git::is_repo(&dir) {
                p.skip = Some("not cloned".into());
                return p;
            }
            if fetch {
                let _ = git::fetch(&dir);
            }
            match git::status(&dir) {
                Err(e) => p.skip = Some(format!("{e:#}")),
                Ok(s) if s.upstream.is_none() => p.skip = Some("no upstream".into()),
                Ok(s) if s.behind > 0 => {
                    p.skip = Some(format!("behind by {}: sync first", s.behind))
                }
                Ok(s) if s.ahead == 0 => p.skip = Some("nothing to push".into()),
                Ok(s) => p.ahead = s.ahead,
            }
            p
        })
        .collect()
}

/// Run a push plan: plain `git push` per repo, reported as `SyncEvent`s
/// (`updated` = pushed). The workspace file is not touched.
pub fn push(ws: &Workspace, plan: &[PushPlanned], tx: &Sender<SyncEvent>) -> Run {
    // ponytail: sequential; reuse the worker pool in `run` if pushing many repos feels slow
    let started = Instant::now();
    let mut run = Run {
        started_at: crate::now(),
        total: plan.len(),
        ..Run::default()
    };
    for p in plan {
        let _ = tx.send(SyncEvent::Started(p.name.clone()));
        let repo = ws.repos().find(|r| r.path == p.path);
        let cur = repo.map(|r| r.state).unwrap_or_default();
        let (state, msg) = match (&p.skip, repo) {
            (Some(why), _) => {
                run.skipped += 1;
                (cur, format!("skipped: {why}"))
            }
            (None, None) => {
                run.skipped += 1;
                (cur, "skipped: unknown repo".into())
            }
            (None, Some(r)) => match git::push(&ws.repo_dir(r)) {
                Ok(()) => {
                    run.updated += 1;
                    (cur, format!("pushed {} commits", p.ahead))
                }
                Err(e) => {
                    run.failed += 1;
                    (State::Error, format!("push failed: {e:#}"))
                }
            },
        };
        let _ = tx.send(SyncEvent::Done {
            name: p.name.clone(),
            state,
            old_hash: None,
            hash: repo.and_then(|r| r.update_hash.clone()),
            msg,
        });
    }
    run.duration_ms = started.elapsed().as_millis() as u64;
    ws.log(
        "push",
        &format!(
            "{} repos: {} pushed, {} failed, {} skipped ({} ms)",
            run.total, run.updated, run.failed, run.skipped, run.duration_ms
        ),
    );
    let _ = tx.send(SyncEvent::Finished(run.clone()));
    run
}

/// One repo in a remove plan; `skip` says why it is left untouched.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RemovePlanned {
    /// Row in the default `list` order.
    pub no: usize,
    pub name: String,
    pub group: Option<String>,
    pub nickname: Option<String>,
    pub url: String,
    pub path: String,
    /// The clone folder goes too (clean and not ahead of upstream).
    pub delete: bool,
    pub skip: Option<String>,
}

/// Entries go; with `delete` the clone folder goes too, but only when it is clean and
/// not ahead of its upstream. Anything else is skipped whole: entry and folder stay.
pub fn remove_plan(ws: &Workspace, repos: &[&Repo], delete: bool) -> Vec<RemovePlanned> {
    repos
        .iter()
        .map(|r| {
            let mut p = RemovePlanned {
                no: ws.list_no(&r.path),
                name: r.name.clone(),
                group: r.group.clone(),
                nickname: r.nickname.clone(),
                url: r.url.clone(),
                path: r.path.clone(),
                delete: false,
                skip: None,
            };
            let dir = ws.repo_dir(r);
            if delete && git::is_repo(&dir) {
                match git::status(&dir) {
                    Err(e) => p.skip = Some(format!("{e:#}")),
                    Ok(s) if s.dirty() => {
                        p.skip = Some(format!("local changes {}", s.dirty_label()))
                    }
                    Ok(s) if s.ahead > 0 => {
                        p.skip = Some(format!("ahead by {}: push first", s.ahead))
                    }
                    Ok(_) => p.delete = true,
                }
            }
            p
        })
        .collect()
}

/// Apply a remove plan: drop the entries (and planned folders), drop emptied `single`
/// groups, save. Returns (entries removed, folders deleted).
pub fn remove(ws: &mut Workspace, plan: &[RemovePlanned]) -> Result<(usize, usize)> {
    let mut deleted = 0;
    let mut gone = Vec::new();
    for p in plan.iter().filter(|p| p.skip.is_none()) {
        if p.delete {
            std::fs::remove_dir_all(ws.root().join(&p.path))
                .with_context(|| format!("delete {}", p.path))?;
            deleted += 1;
        }
        gone.push(p.path.clone());
        ws.log(
            "remove",
            &format!(
                "{} ({}, folder {})",
                p.name,
                p.path,
                if p.delete { "deleted" } else { "kept" }
            ),
        );
    }
    for g in &mut ws.data.groups {
        for r in g.repos.iter().filter(|r| gone.contains(&r.path)) {
            let up = if g.kind.is_listed() {
                r.upstream_name() // what the owner lists it as, whatever `set --name` did
            } else {
                r.name.clone()
            };
            if !g.removed.contains(&up) {
                g.removed.push(up);
            }
        }
        g.repos.retain(|r| !gone.contains(&r.path));
    }
    ws.data
        .groups
        .retain(|g| g.kind != Kind::Single || !g.repos.is_empty());
    ws.save()?;
    Ok((gone.len(), deleted))
}

/// One repo in a move plan.
#[derive(Debug, Clone, serde::Serialize)]
pub struct MovePlanned {
    pub name: String,
    pub from: String,
    pub to: String,
    pub skip: Option<String>,
}

/// New path per repo: `to` for one repo, else `into/<folder name>`. `dst_root` is the root
/// the new paths are relative to (another workspace's when moving across); a target outside
/// it is stored absolute. Skips: already there, target exists.
pub fn move_plan(
    ws: &Workspace,
    dst: Option<&Workspace>,
    repos: &[&Repo],
    into: Option<&str>,
    to: Option<&str>,
) -> Vec<MovePlanned> {
    // `dst`: another workspace the entries go to; its root anchors the new paths and its
    // entries count as taken paths, so a repo it already tracks is not added a second time
    let holder = dst.unwrap_or(ws);
    let dst_root = holder.root();
    let dst_root =
        crate::config::normalize(&std::path::absolute(&dst_root).unwrap_or(dst_root.clone()));
    let src_root = crate::config::normalize(&std::path::absolute(ws.root()).unwrap_or(ws.root()));
    let same_ws = dst.is_none();
    repos
        .iter()
        .map(|r| {
            let from_abs = crate::config::normalize(&src_root.join(&r.path));
            let folder = Path::new(&r.path)
                .file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_else(|| r.name.clone());
            let to = match (to, into) {
                (Some(t), _) => t.to_string(),
                (None, Some(d)) => format!("{}/{folder}", d.trim_end_matches('/')),
                (None, None) => r.path.clone(),
            };
            let abs = crate::config::normalize(&dst_root.join(&to));
            let to = match abs.strip_prefix(&dst_root) {
                Ok(rel) if !rel.as_os_str().is_empty() => rel.to_string_lossy().to_string(),
                _ => abs.to_string_lossy().to_string(),
            };
            let mut p = MovePlanned {
                name: r.name.clone(),
                from: r.path.clone(),
                to,
                skip: None,
            };
            // order: a no-op first, then a path the holding workspace already tracks (so no
            // second entry for one folder), then the carry-over of a clone that already sits at
            // the target (recorded by its absolute path), then anything else on disk
            let tracked = holder.repos().any(|x| x.path == p.to);
            if same_ws && abs == from_abs {
                p.skip = Some(format!("already at {}", p.to));
            } else if tracked {
                p.skip = Some(match dst {
                    Some(d) => format!(
                        "target exists: {} (an entry of workspace {})",
                        p.to,
                        crate::config::registry_name(&d.file)
                    ),
                    None => format!("target exists: {} (another entry)", p.to),
                });
            } else if abs == from_abs {
                // cross-workspace, folder already in place: the entry changes hands, no rename
            } else if abs.exists() {
                p.skip = Some(format!("target exists: {}", p.to));
            }
            p
        })
        .collect()
}

/// Apply a move plan: rename the folder when it is on disk (`fs::rename`, so nothing inside is
/// touched; `ponytail:` same filesystem only, no copy+delete), then update the entry's `path`,
/// or with `dst` move the entry into that workspace (under a `single` group with the repo url,
/// the source group remembering the name in `removed`). Saves after each repo. Returns the count.
pub fn move_repos(
    ws: &mut Workspace,
    mut dst: Option<&mut Workspace>,
    plan: &[MovePlanned],
) -> Result<usize> {
    let root = ws.root();
    let dst_root = dst
        .as_ref()
        .map(|d| d.root())
        .unwrap_or_else(|| root.clone());
    let mut moved = 0;
    for p in plan.iter().filter(|p| p.skip.is_none()) {
        let (from, to) = (root.join(&p.from), dst_root.join(&p.to));
        let same_place =
            crate::config::normalize(&std::path::absolute(&from).unwrap_or(from.clone()))
                == crate::config::normalize(&std::path::absolute(&to).unwrap_or(to.clone()));
        if from.exists() && !same_place {
            if let Some(d) = to.parent() {
                std::fs::create_dir_all(d)?;
            }
            std::fs::rename(&from, &to)
                .with_context(|| format!("move {} -> {}", from.display(), to.display()))?;
        }
        match dst.as_deref_mut() {
            None => {
                for r in ws.repos_mut().filter(|r| r.path == p.from) {
                    r.path = p.to.clone();
                }
            }
            Some(dst) => {
                for g in &mut ws.data.groups {
                    if let Some(i) = g.repos.iter().position(|r| r.path == p.from) {
                        let mut r = g.repos.remove(i);
                        let up = if g.kind.is_listed() {
                            r.upstream_name() // what the owner lists it as, whatever `set --name` did
                        } else {
                            r.name.clone()
                        };
                        if !g.removed.contains(&up) {
                            g.removed.push(up);
                        }
                        r.path = p.to.clone();
                        let url = r.url.clone();
                        dst.group_mut(&url, Kind::Single).repos.push(r);
                    }
                }
                ws.data
                    .groups
                    .retain(|g| g.kind != Kind::Single || !g.repos.is_empty());
                dst.save()?;
            }
        }
        ws.save()?;
        match dst.as_deref() {
            None => ws.log("move", &format!("{} {} -> {}", p.name, p.from, p.to)),
            Some(d) => {
                let (src_name, dst_name) = (
                    crate::config::registry_name(&ws.file),
                    crate::config::registry_name(&d.file),
                );
                ws.log(
                    "move-out",
                    &format!("{} {} -> workspace {dst_name} ({})", p.name, p.from, p.to),
                );
                d.log(
                    "move-in",
                    &format!("{} {} <- workspace {src_name} ({})", p.name, p.to, p.from),
                );
            }
        }
        moved += 1;
    }
    Ok(moved)
}
