//! What `info` (and the dashboard's detail popup) says about one repo beyond the workspace
//! entry: facts from the clone (`git`), the activity verdict, and time arithmetic.

use crate::config::{Activity, Repo};
use crate::git;
use crate::github::RepoInfo;
use crate::sync;
use std::path::Path;

/// Facts read from a clone. Every field is what `git` gave; `None` where it gave nothing
/// (an empty repo, a folder that is not a clone).
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct Local {
    pub last_hash: Option<String>,
    pub last_date: Option<String>,
    pub last_subject: Option<String>,
    pub commits: Option<usize>,
    /// Commits in the last `Activity::active_days`.
    pub recent: Option<usize>,
    pub authors: Option<usize>,
    pub first_date: Option<String>,
    pub branches_local: usize,
    pub branches_remote: usize,
    pub submodules: git::Submodules,
}

pub fn local(dir: &Path, act: Activity) -> Local {
    let c = git::last_commit(dir);
    let (branches_local, branches_remote) = git::branch_counts(dir);
    Local {
        last_hash: c.as_ref().map(|c| c.hash.clone()),
        last_date: c.as_ref().map(|c| c.date.clone()),
        last_subject: c.map(|c| c.subject),
        commits: git::commit_count(dir, None),
        recent: git::commit_count(dir, Some(act.active_days)),
        authors: git::author_count(dir),
        first_date: git::first_commit_date(dir),
        branches_local,
        branches_remote,
        submodules: git::submodule_status(dir),
    }
}

/// The GitHub block of `info` and the detail popup, one `(label, value)` per row.
pub fn github_rows(g: &RepoInfo) -> Vec<(&'static str, String)> {
    let n = |v: Option<usize>| v.map(|n| n.to_string()).unwrap_or("-".into());
    vec![
        ("stars", g.stargazers_count.to_string()),
        ("forks", g.forks_count.to_string()),
        ("watchers", g.subscribers_count.to_string()),
        (
            "open issues",
            format!("{} (issues and pull requests)", g.open_issues_count),
        ),
        ("releases", n(g.releases)),
        ("contributors", n(g.contributors)),
        (
            "commits",
            format!(
                "{} on {}, {} recent",
                n(g.commits),
                g.default_branch.as_deref().unwrap_or("default branch"),
                n(g.recent)
            ),
        ),
        ("created", when(g.created_at.as_deref())),
        ("pushed", when(g.pushed_at.as_deref())),
        (
            "license",
            g.license
                .as_ref()
                .and_then(|l| l.spdx_id.clone().or(l.name.clone()))
                .unwrap_or("-".into()),
        ),
    ]
}

/// Days from an ISO 8601 instant (`2026-10-30T12:00:00Z`, or with an offset as `git log %cI`
/// prints it) to now; `None` when it does not parse.
pub fn days_since(iso: &str) -> Option<i64> {
    let t: jiff::Timestamp = iso.parse().ok()?;
    Some((jiff::Timestamp::now().as_second() - t.as_second()) / 86_400)
}

/// `today`, `yesterday`, `12 days`, `3 months`, `2 years 4 months`.
pub fn span(days: i64) -> String {
    let d = days.max(0);
    match d {
        0 => "today".into(),
        1 => "yesterday".into(),
        2..=59 => format!("{d} days"),
        60..=364 => format!("{} months", d / 30),
        _ => {
            let (y, m) = (d / 365, (d % 365) / 30);
            if m == 0 {
                format!("{y} years")
            } else {
                format!("{y} years {m} months")
            }
        }
    }
}

/// `2026-10-30 (12 days ago)` for an instant, `-` for none.
pub fn when(iso: Option<&str>) -> String {
    match iso {
        None => "-".into(),
        Some(s) => match days_since(s) {
            Some(0) => format!("{} (today)", &s[..s.len().min(10)]),
            Some(d) => format!("{} ({} ago)", &s[..s.len().min(10)], span(d)),
            None => s.to_string(),
        },
    }
}

/// `active` when the last push is within `active_days`, `quiet` within `quiet_days`, else
/// `stale`; `archived` wins, `unknown` without a date.
pub fn verdict(archived: bool, last_push: Option<&str>, act: Activity) -> &'static str {
    if archived {
        return "archived";
    }
    match last_push.and_then(days_since) {
        None => "unknown",
        Some(d) if d <= act.active_days as i64 => "active",
        Some(d) if d <= act.quiet_days as i64 => "quiet",
        Some(_) => "stale",
    }
}

/// `active (37 commits in 90 days, last push 12 days ago)`.
pub fn verdict_line(
    archived: bool,
    last_push: Option<&str>,
    recent: Option<usize>,
    act: Activity,
) -> String {
    let v = verdict(archived, last_push, act);
    let mut parts = vec![];
    if let Some(n) = recent {
        parts.push(format!("{n} commits in {} days", act.active_days));
    }
    match last_push.and_then(days_since) {
        Some(0) => parts.push("last push today".into()),
        Some(d) => parts.push(format!("last push {} ago", span(d))),
        None => {}
    }
    if parts.is_empty() {
        v.to_string()
    } else {
        format!("{v} ({})", parts.join(", "))
    }
}

/// One workspace repo as `info` and the detail popup show it: the same header and rows.
pub struct Entry<'a> {
    pub r: &'a Repo,
    /// Row in the default `list` order, 0 when unknown.
    pub no: usize,
    pub workspace: &'a str,
    pub dir: &'a Path,
    pub cloned: bool,
    pub status: Option<&'a git::Status>,
    pub facts: Option<&'a Local>,
    /// GitHub facts, or why there are none; `None` when not asked (or still loading).
    pub github: Option<&'a Result<RepoInfo, String>>,
    pub github_loading: bool,
    pub act: Activity,
}

impl Entry<'_> {
    /// `alpha  #3  workspace lab  group tools`
    pub fn header(&self) -> String {
        format!(
            "{}  #{}  workspace {}{}",
            self.r.name,
            self.no,
            self.workspace,
            self.r
                .group
                .as_deref()
                .map(|g| format!("  group {g}"))
                .unwrap_or_default()
        )
    }

    /// `(label, value)` rows: entry (with `auth` / `on_dirty`), live git state, last sync,
    /// clone facts, verdict, GitHub block (`github` then its rows), error, description. A label with an empty value is a
    /// section line.
    pub fn rows(&self) -> Vec<(&'static str, String)> {
        let r = self.r;
        let n = |v: Option<usize>| v.map(|n| n.to_string()).unwrap_or("-".into());
        let mut kv: Vec<(&'static str, String)> = vec![
            ("url", r.url.clone()),
            ("ssh_url", r.ssh_url.clone().unwrap_or("-".into())),
            (
                "path",
                format!(
                    "{}{}",
                    self.dir.display(),
                    if self.cloned { "" } else { "  (not cloned)" }
                ),
            ),
            ("nickname", r.nickname.clone().unwrap_or("-".into())),
            ("sync", if r.sync { "on" } else { "off" }.into()),
            (
                "auth",
                r.auth
                    .map(|a| format!("{a:?}").to_lowercase())
                    .unwrap_or("(default)".into()),
            ),
            (
                "on_dirty",
                r.on_dirty
                    .map(|o| o.name().to_string())
                    .unwrap_or("(not decided)".into()),
            ),
            (
                "state",
                sync::live_state(r.state, self.status).name().into(),
            ),
        ];
        if let Some(s) = self.status {
            kv.push((
                "branch",
                format!(
                    "{}  ahead {} behind {}  {}",
                    s.branch,
                    s.ahead,
                    s.behind,
                    s.dirty_label()
                ),
            ));
        }
        kv.push((
            "last sync",
            format!("{}  {}", r.updated_at.as_deref().unwrap_or("-"), r.hash8()),
        ));
        if let Some(f) = self.facts {
            kv.push((
                "last commit",
                format!(
                    "{}  {}  {}",
                    f.last_hash.as_deref().unwrap_or("-"),
                    when(f.last_date.as_deref()),
                    f.last_subject.as_deref().unwrap_or("")
                ),
            ));
            kv.push((
                "commits",
                format!(
                    "{} total, {} in {} days, {} authors",
                    n(f.commits),
                    n(f.recent),
                    self.act.active_days,
                    n(f.authors)
                ),
            ));
            kv.push(("first commit", when(f.first_date.as_deref())));
            kv.push((
                "branches",
                format!("{} local, {} remote", f.branches_local, f.branches_remote),
            ));
            let sm = f.submodules;
            kv.push((
                "submodules",
                format!(
                    "{}: {}{}{}",
                    if r.submodules { "on" } else { "off" },
                    sm.total,
                    if sm.uninit > 0 {
                        format!(", {} not initialized", sm.uninit)
                    } else {
                        String::new()
                    },
                    if sm.moved > 0 {
                        format!(", {} at another commit", sm.moved)
                    } else {
                        String::new()
                    },
                ),
            ));
        } else {
            kv.push(("submodules", if r.submodules { "on" } else { "off" }.into()));
        }
        kv.push((
            "default branch",
            r.default_branch.clone().unwrap_or("-".into()),
        ));
        kv.push((
            "flags",
            match (r.archived, r.fork) {
                (true, true) => "archived, fork".into(),
                (true, false) => "archived".into(),
                (false, true) => "fork".into(),
                _ => "-".into(),
            },
        ));
        let last_push = r
            .pushed_at
            .as_deref()
            .or(self.facts.and_then(|f| f.last_date.as_deref()));
        kv.push((
            "activity",
            format!(
                "{}  (active <= {} days, quiet <= {} days)",
                verdict_line(
                    r.archived,
                    last_push,
                    self.facts.and_then(|f| f.recent),
                    self.act
                ),
                self.act.active_days,
                self.act.quiet_days
            ),
        ));
        match self.github {
            Some(Ok(g)) => {
                kv.push(("github", String::new()));
                kv.extend(github_rows(g));
            }
            Some(Err(e)) => kv.push(("github", e.clone())),
            None if self.github_loading => kv.push(("github", "loading...".into())),
            None => {}
        }
        if let Some(e) = &r.error {
            kv.push(("error", e.clone()));
        }
        if !r.description.short.is_empty() {
            kv.push(("description", r.description.short.clone()));
        }
        kv
    }
}
