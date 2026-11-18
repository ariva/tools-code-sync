//! What `info` (and the dashboard's detail popup) says about one repo beyond the workspace
//! entry: facts from the clone (`git`), the activity verdict, and time arithmetic.

use crate::config::{self, Activity, Repo};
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
    /// Tip of the current branch's upstream as of the last fetch.
    pub remote_hash: Option<String>,
    pub remote_date: Option<String>,
    pub remote_subject: Option<String>,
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
    let u = git::upstream_commit(dir);
    let (branches_local, branches_remote) = git::branch_counts(dir);
    Local {
        last_hash: c.as_ref().map(|c| c.hash.clone()),
        last_date: c.as_ref().map(|c| c.date.clone()),
        last_subject: c.map(|c| c.subject),
        remote_hash: u.as_ref().map(|c| c.hash.clone()),
        remote_date: u.as_ref().map(|c| c.date.clone()),
        remote_subject: u.map(|c| c.subject),
        commits: git::commit_count(dir, None),
        recent: git::commit_count(dir, Some(act.active_days)),
        authors: git::author_count(dir),
        first_date: git::first_commit_date(dir),
        branches_local,
        branches_remote,
        submodules: git::submodule_status(dir),
    }
}

/// One line of `info` and the detail popup.
#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    /// A group header, one of `SECTIONS`.
    Section(&'static str),
    Item(&'static str, String),
    /// Unnumbered text under a header (`loading...`, why GitHub gave nothing).
    Note(String),
}

/// The groups in reading order. A section's number is its place here, so it is the same for
/// a repo that shows only some of them.
pub const SECTIONS: [&str; 7] = [
    "repo",
    "activity",
    "state",
    "commits",
    "structure",
    "settings",
    "github",
];

/// Rows with their numbers: `2.` for a section, `2.1` for its rows, empty for a note.
pub fn numbered(rows: Vec<Row>) -> Vec<(String, Row)> {
    let (mut sec, mut item) = (0, 0);
    rows.into_iter()
        .map(|row| {
            let no = match &row {
                Row::Section(name) => {
                    sec = SECTIONS.iter().position(|s| s == name).map_or(0, |i| i + 1);
                    item = 0;
                    format!("{sec}.")
                }
                Row::Item(..) => {
                    item += 1;
                    format!("{sec}.{item}")
                }
                Row::Note(_) => String::new(),
            };
            (no, row)
        })
        .collect()
}

/// `----- 4. commits -----...`, 62 wide.
pub fn divider(no: &str, name: &str) -> String {
    format!("{:-<62}", format!("----- {no} {name} "))
}

/// The lines `info` prints: a blank line and a divider per section, `  4.2  remote commit   ...`.
pub fn text(rows: Vec<Row>) -> Vec<String> {
    numbered(rows)
        .into_iter()
        .flat_map(|(no, row)| match row {
            Row::Section(name) => vec![String::new(), divider(&no, name)],
            Row::Item(k, v) => vec![format!("  {no:<4} {k:<15} {v}")],
            Row::Note(t) => vec![format!("       {t}")],
        })
        .collect()
}

/// Only the named sections (a URL outside the workspace has no state, commits or settings).
pub fn only(rows: Vec<Row>, sections: &[&str]) -> Vec<Row> {
    let mut keep = false;
    rows.into_iter()
        .filter(|row| {
            if let Row::Section(name) = row {
                keep = sections.contains(name);
            }
            keep
        })
        .collect()
}

/// The GitHub block of `info` and the detail popup, one `(label, value)` per row.
fn github_rows(g: &RepoInfo) -> Vec<(&'static str, String)> {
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
    stamp(iso, |s| s[..s.len().min(10)].to_string())
}

/// `2026-10-30 14:05 (12 days ago)`: `when` to the minute.
pub fn when_minute(iso: Option<&str>) -> String {
    stamp(iso, config::minute)
}

fn stamp(iso: Option<&str>, cut: fn(&str) -> String) -> String {
    match iso {
        None => "-".into(),
        Some(s) => match days_since(s) {
            Some(0) => format!("{} (today)", cut(s)),
            Some(d) => format!("{} ({} ago)", cut(s), span(d)),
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

/// A workspace repo's verdict for a table cell (`list`, dashboard): the last GitHub push, else
/// `head` (HEAD's date, live or as the file recorded it); the repo's own thresholds over `act`.
pub fn repo_verdict(r: &Repo, head: Option<&str>, act: Activity) -> &'static str {
    verdict(
        r.archived,
        r.pushed_at.as_deref().or(head),
        r.activity.unwrap_or(act),
    )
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

    /// Every row, always: what it is, the verdict, how it is now, commits, structure,
    /// settings, GitHub. A value nobody has is `-`, so a row keeps its number in every repo.
    pub fn rows(&self) -> Vec<Row> {
        use Row::{Item, Note, Section};
        let r = self.r;
        let dash = || "-".to_string();
        let opt = |v: &Option<String>| v.clone().unwrap_or_else(dash);
        let n = |v: Option<usize>| v.map(|n| n.to_string()).unwrap_or_else(dash);
        let commit =
            |hash: &Option<String>, date: &Option<String>, subject: &Option<String>| match hash {
                None => dash(),
                Some(h) => format!(
                    "{h}  {}  {}",
                    when_minute(date.as_deref()),
                    subject.as_deref().unwrap_or("")
                ),
            };
        let f = self.facts;
        let gh = self.github.and_then(|g| g.as_ref().ok());
        let last_push = r
            .pushed_at
            .as_deref()
            .or(f.and_then(|f| f.last_date.as_deref()));
        let recent = f.and_then(|f| f.recent).or(gh.and_then(|g| g.recent));
        let on = if r.submodules { "on" } else { "off" };
        let mut kv = vec![
            Section("repo"),
            // the header's two facts again, so a copied section stands on its own
            Item(
                "no.",
                if self.no == 0 {
                    dash()
                } else {
                    self.no.to_string()
                },
            ),
            Item("name", r.name.clone()),
            Item(
                "description",
                Some(r.description.short.clone())
                    .filter(|d| !d.is_empty())
                    .unwrap_or_else(dash),
            ),
            Item("nickname", opt(&r.nickname)),
            Item("url", r.url.clone()),
            Item("ssh_url", opt(&r.ssh_url)),
            Item(
                "path",
                if self.dir.as_os_str().is_empty() {
                    dash()
                } else {
                    format!(
                        "{}{}",
                        self.dir.display(),
                        if self.cloned { "" } else { "  (not cloned)" }
                    )
                },
            ),
            Section("activity"),
            Item(
                "verdict",
                verdict_line(r.archived, last_push, recent, self.act),
            ),
            Item(
                "thresholds",
                format!(
                    "active <= {} days, quiet <= {} days",
                    self.act.active_days, self.act.quiet_days
                ),
            ),
            Section("state"),
            Item(
                "state",
                sync::live_state(r.state, self.status).name().into(),
            ),
            Item(
                "branch",
                self.status.map_or_else(dash, |s| {
                    format!(
                        "{}  ahead {} behind {}  {}",
                        s.branch,
                        s.ahead,
                        s.behind,
                        s.dirty_label()
                    )
                }),
            ),
            Item(
                "last sync",
                format!("{}  {}", r.updated_at.as_deref().unwrap_or("-"), r.hash8()),
            ),
            Item("error", opt(&r.error)),
            Section("commits"),
            Item(
                "local commit",
                f.map_or_else(dash, |f| {
                    commit(&f.last_hash, &f.last_date, &f.last_subject)
                }),
            ),
            Item(
                "remote commit",
                f.map_or_else(dash, |f| {
                    commit(&f.remote_hash, &f.remote_date, &f.remote_subject)
                }),
            ),
            Item(
                "first commit",
                f.map_or_else(dash, |f| when(f.first_date.as_deref())),
            ),
            Item(
                "commits",
                f.map_or_else(dash, |f| {
                    format!(
                        "{} total, {} in {} days, {} authors",
                        n(f.commits),
                        n(f.recent),
                        self.act.active_days,
                        n(f.authors)
                    )
                }),
            ),
            Section("structure"),
            Item(
                "branches",
                f.map_or_else(dash, |f| {
                    format!("{} local, {} remote", f.branches_local, f.branches_remote)
                }),
            ),
            Item("default branch", opt(&r.default_branch)),
            Item(
                "submodules",
                match f.map(|f| f.submodules) {
                    None => on.into(),
                    Some(sm) => format!(
                        "{on}: {}{}{}",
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
                },
            ),
            Item(
                "flags",
                match (r.archived, r.fork) {
                    (true, true) => "archived, fork".into(),
                    (true, false) => "archived".into(),
                    (false, true) => "fork".into(),
                    _ => "normal repo".into(),
                },
            ),
            Section("settings"),
            Item("sync", if r.sync { "on" } else { "off" }.into()),
            Item(
                "auth",
                r.auth
                    .map(|a| format!("{a:?}").to_lowercase())
                    .unwrap_or("(default)".into()),
            ),
            Item(
                "on_dirty",
                r.on_dirty
                    .map(|o| o.name().to_string())
                    .unwrap_or("(not decided)".into()),
            ),
            Section("github"),
        ];
        match self.github {
            Some(Ok(g)) => kv.extend(github_rows(g).into_iter().map(|(k, v)| Item(k, v))),
            Some(Err(e)) => kv.push(Note(e.clone())),
            None if self.github_loading => kv.push(Note("loading...".into())),
            None => kv.push(Note("not fetched".into())),
        }
        kv
    }
}
