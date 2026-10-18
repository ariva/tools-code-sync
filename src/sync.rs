//! Plan then act: decide per repo (clone / pull / fetch / stash / skip), then run
//! the plan on N threads. Never prints: progress goes out as `SyncEvent`s.

use anyhow::{Context, Result};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Mutex;
use std::sync::mpsc::Sender;
use std::time::Instant;

use crate::config::{Auth, CloneOpts, Kind, OnDirty, Opts, Repo, State, SyncMode, Workspace};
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
pub fn select<'a>(ws: &'a Workspace, names: &[String], all: bool) -> Vec<&'a Repo> {
    let keys: Vec<String> = ws.resolve_repos(names).unwrap_or_default();
    ws.repos()
        .filter(|r| {
            if names.is_empty() {
                all || r.sync
            } else {
                keys.contains(&r.path)
            }
        })
        .collect()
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

fn pull(dir: &Path, old: Option<&str>) -> Outcome {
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
                outcome(State::UpToDate, Some(h), msg)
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
    let up = git::upstream_head(dir);
    match (up.as_deref() != Some(head.as_str()) && up.is_some(), dirty) {
        (true, _) => outcome(
            State::NeedsUpdate,
            Some(head),
            "fetched; upstream ahead, branch untouched",
        ),
        (false, true) => outcome(
            State::Dirty,
            Some(head),
            "fetched; local changes, nothing to pull",
        ),
        (false, false) => outcome(State::UpToDate, Some(head), "up to date"),
    }
}

fn stash_pull(dir: &Path, old: Option<&str>) -> Outcome {
    if let Err(e) = git::stash_push(dir) {
        return failed(e);
    }
    let mut out = pull(dir, old);
    if let Err(e) = git::stash_pop(dir) {
        let m = format!("stash pop failed, stash kept: {e}");
        out = Outcome {
            state: State::Error,
            hash: out.hash,
            msg: m.clone(),
            error: Some(m),
            touched: true,
        };
    } else if out.state == State::UpToDate {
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
        Action::Clone => match git::clone(
            &clone_url(r, o.default_auth),
            dir,
            o.clone.depth,
            o.clone.submodules,
        ) {
            Ok(()) => outcome(State::UpToDate, git::head(dir).ok(), "cloned"),
            Err(e) => failed(e),
        },
        Action::Pull => pull(dir, old),
        Action::Fetch => fetch_only(dir, p.dirty),
        Action::Stash => stash_pull(dir, old),
        Action::Skip => Outcome {
            state: State::Dirty,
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
                    let mut w = ws.lock().unwrap();
                    if let Some(r) = w.find_repo_mut(&p.path) {
                        if let Some(d) = decided {
                            r.on_dirty = Some(d);
                        }
                        r.state = out.state;
                        r.error = out.error.clone();
                        if out.touched {
                            r.updated_at = Some(crate::now());
                            if out.hash.is_some() {
                                r.update_hash = out.hash.clone();
                            }
                        }
                    }
                    let _ = w.save();
                    drop(w);
                    let mut c = counts.lock().unwrap();
                    match (&p.action, out.state) {
                        (_, State::Error) => c.failed += 1,
                        (Action::Clone, _) => c.cloned += 1,
                        (Action::Skip, _) | (Action::AskDirty, State::Dirty) if !out.touched => {
                            c.skipped += 1
                        }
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
    let _ = tx.send(SyncEvent::Finished(run.clone()));
    Ok(run)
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
    let _ = tx.send(SyncEvent::Finished(run.clone()));
    run
}

/// One repo in a remove plan; `skip` says why it is left untouched.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RemovePlanned {
    pub name: String,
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
                name: r.name.clone(),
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
    dst_root: &Path,
    repos: &[&Repo],
    into: Option<&str>,
    to: Option<&str>,
) -> Vec<MovePlanned> {
    let dst_root =
        crate::config::normalize(&std::path::absolute(dst_root).unwrap_or(dst_root.into()));
    let src_root = crate::config::normalize(&std::path::absolute(ws.root()).unwrap_or(ws.root()));
    let same_ws = dst_root == src_root;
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
            if abs == from_abs {
                // the folder is already there: nothing to do in one workspace, only the
                // entry to carry over into another (a clone recorded by its absolute path)
                if same_ws {
                    p.skip = Some(format!("already at {}", p.to));
                }
            } else if abs.exists() {
                p.skip = Some(format!("target exists: {}", p.to));
            } else if same_ws && ws.repos().any(|x| x.path == p.to) {
                p.skip = Some(format!("target exists: {} (another entry)", p.to));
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
        moved += 1;
    }
    Ok(moved)
}
