//! Thin wrappers over the `git` binary on PATH. Shelling out reuses the
//! user's SSH agent, credential helper and git config (git-same does the same).

use anyhow::{Result, bail};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU8, Ordering};

/// `-v` count; at 1+ every git command is echoed to stderr.
pub static VERBOSITY: AtomicU8 = AtomicU8::new(0);

pub struct Out {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

impl Out {
    pub fn last_err(&self) -> String {
        self.stderr
            .lines()
            .last()
            .unwrap_or("git failed")
            .trim()
            .to_string()
    }
}

pub fn run(cwd: Option<&Path>, args: &[&str]) -> Result<Out> {
    let v = VERBOSITY.load(Ordering::Relaxed);
    if v > 0 {
        // a line that can be pasted back into a shell: the folder as `-C DIR`
        match cwd {
            Some(d) => eprintln!("+ git -C {} {}", d.display(), args.join(" ")),
            None => eprintln!("+ git {}", args.join(" ")),
        }
    }
    let mut cmd = Command::new("git");
    cmd.args(args).env("GIT_TERMINAL_PROMPT", "0");
    if let Some(d) = cwd {
        cmd.current_dir(d);
    }
    let o = cmd.output()?;
    if v > 1 {
        // -vv: the outcome too, so a failing step is visible without the summary
        let err = String::from_utf8_lossy(&o.stderr);
        match (o.status.success(), err.lines().last()) {
            (true, _) => eprintln!("  = ok"),
            (false, Some(l)) => eprintln!("  = exit {}: {l}", o.status.code().unwrap_or(-1)),
            (false, None) => eprintln!("  = exit {}", o.status.code().unwrap_or(-1)),
        }
    }
    Ok(Out {
        ok: o.status.success(),
        stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
    })
}

fn must(cwd: Option<&Path>, args: &[&str]) -> Result<String> {
    let o = run(cwd, args)?;
    if !o.ok {
        bail!("{}", o.last_err());
    }
    Ok(o.stdout.trim().to_string())
}

pub fn clone(url: &str, dest: &Path, depth: u32) -> Result<()> {
    let mut args = vec!["clone", "--quiet"];
    let d = depth.to_string();
    if depth > 0 {
        args.extend(["--depth", &d]);
    }
    args.extend(["--", url]);
    let dest = dest.to_string_lossy();
    args.push(&dest);
    if let Some(p) = Path::new(dest.as_ref()).parent() {
        std::fs::create_dir_all(p)?;
    }
    must(None, &args).map(drop)
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Status {
    pub branch: String,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub staged: u32,
    pub unstaged: u32,
    pub untracked: u32,
    /// HEAD's committer date (`%cI`), `None` in an empty repo.
    pub committed_at: Option<String>,
}

impl Status {
    pub fn dirty(&self) -> bool {
        self.staged + self.unstaged + self.untracked > 0
    }
    /// `+1 ~2 ?3`, or `clean`.
    pub fn dirty_label(&self) -> String {
        if !self.dirty() {
            return "clean".into();
        }
        let mut s = vec![];
        if self.staged > 0 {
            s.push(format!("+{}", self.staged));
        }
        if self.unstaged > 0 {
            s.push(format!("~{}", self.unstaged));
        }
        if self.untracked > 0 {
            s.push(format!("?{}", self.untracked));
        }
        s.join(" ")
    }
}

/// Parse `git status -b --porcelain` output.
pub fn parse_status(text: &str) -> Status {
    let mut st = Status::default();
    for line in text.lines() {
        if let Some(head) = line.strip_prefix("## ") {
            // `main...origin/main [ahead 1, behind 2]`, `main`, `No commits yet on main`, `HEAD (no branch)`
            let (names, extra) = match head.find(" [") {
                Some(i) => (&head[..i], &head[i + 2..head.len() - 1]),
                None => (head, ""),
            };
            match names.split_once("...") {
                Some((b, u)) => {
                    st.branch = b.into();
                    st.upstream = Some(u.into());
                }
                None => st.branch = names.into(),
            }
            for part in extra.split(", ") {
                if let Some(n) = part.strip_prefix("ahead ") {
                    st.ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = part.strip_prefix("behind ") {
                    st.behind = n.parse().unwrap_or(0);
                }
            }
            continue;
        }
        let mut c = line.chars();
        let (x, y) = (c.next().unwrap_or(' '), c.next().unwrap_or(' '));
        if x == '?' {
            st.untracked += 1;
            continue;
        }
        if x == '!' {
            continue;
        }
        if x != ' ' {
            st.staged += 1;
        }
        if y != ' ' {
            st.unstaged += 1;
        }
    }
    st
}

pub fn status(dir: &Path) -> Result<Status> {
    let mut st = parse_status(&must(Some(dir), &["status", "-b", "--porcelain"])?);
    st.committed_at = last_commit(dir).map(|c| c.date);
    Ok(st)
}

/// `git submodule update --init --recursive`: every submodule checked out at the commit the
/// superproject records, cloned first when missing. Returns how many it moved: git prints
/// `Submodule path 'x': checked out '<sha>'` per submodule it touched, nothing when all are
/// in place (the `registered for path` line of a first init is not a move).
pub fn submodule_update(dir: &Path) -> Result<usize> {
    must(Some(dir), &["submodule", "update", "--init", "--recursive"])
        .map(|out| out.lines().filter(|l| l.contains(": checked out ")).count())
}

/// One commit (HEAD, or the upstream tip): short hash, committer date (ISO 8601 with offset), subject.
pub struct Commit {
    pub hash: String,
    pub date: String,
    pub subject: String,
}

pub fn last_commit(dir: &Path) -> Option<Commit> {
    commit_at(dir, "HEAD")
}

/// The tip of the current branch's upstream as of the last fetch; `None` without an upstream
/// (detached HEAD, a branch never pushed).
pub fn upstream_commit(dir: &Path) -> Option<Commit> {
    commit_at(dir, "@{u}")
}

fn commit_at(dir: &Path, rev: &str) -> Option<Commit> {
    let line = must(Some(dir), &["log", "-1", "--format=%h%x09%cI%x09%s", rev]).ok()?;
    let mut it = line.splitn(3, '\t');
    Some(Commit {
        hash: it.next()?.to_string(),
        date: it.next()?.to_string(),
        subject: it.next().unwrap_or("").to_string(),
    })
}

/// Commits reachable from HEAD, all of them or only the last `days`. A shallow clone counts
/// what it has.
pub fn commit_count(dir: &Path, days: Option<u32>) -> Option<usize> {
    let since = days.map(|d| format!("--since={d}.days"));
    let mut args = vec!["rev-list", "--count", "HEAD"];
    if let Some(s) = &since {
        args.push(s);
    }
    must(Some(dir), &args).ok()?.parse().ok()
}

/// Date of the oldest root commit under HEAD (`%cI`), the repo's birthday.
pub fn first_commit_date(dir: &Path) -> Option<String> {
    must(
        Some(dir),
        &["log", "--max-parents=0", "--format=%cI", "HEAD"],
    )
    .ok()?
    .lines()
    .map(str::to_string)
    .min()
}

/// Distinct authors on HEAD's history.
pub fn author_count(dir: &Path) -> Option<usize> {
    Some(
        must(Some(dir), &["shortlog", "-sn", "HEAD"])
            .ok()?
            .lines()
            .filter(|l| !l.trim().is_empty())
            .count(),
    )
}

/// `(local, remote)` branch counts; the remote `HEAD` pointer is not a branch.
pub fn branch_counts(dir: &Path) -> (usize, usize) {
    let out = must(Some(dir), &["branch", "-a", "--format=%(refname)"]).unwrap_or_default();
    let local = out.lines().filter(|l| l.starts_with("refs/heads/")).count();
    let remote = out
        .lines()
        .filter(|l| l.starts_with("refs/remotes/") && !l.ends_with("/HEAD"))
        .count();
    (local, remote)
}

/// `git submodule status --recursive` summed up: how many, how many never initialized (`-`),
/// how many at another commit than the superproject records (`+`, or `U` in conflict).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Submodules {
    pub total: usize,
    pub uninit: usize,
    pub moved: usize,
}

pub fn submodule_status(dir: &Path) -> Submodules {
    let out = run(Some(dir), &["submodule", "status", "--recursive"])
        .ok()
        .filter(|o| o.ok)
        .map(|o| o.stdout)
        .unwrap_or_default();
    let mut s = Submodules::default();
    for l in out.lines().filter(|l| !l.trim().is_empty()) {
        s.total += 1;
        match l.chars().next() {
            Some('-') => s.uninit += 1,
            Some('+') | Some('U') => s.moved += 1,
            _ => {}
        }
    }
    s
}

pub fn fetch(dir: &Path) -> Result<()> {
    must(Some(dir), &["fetch", "--quiet", "--prune"]).map(drop)
}

pub enum Pull {
    Ok,
    Diverged,
}

pub fn pull_ff(dir: &Path) -> Result<Pull> {
    let o = run(Some(dir), &["pull", "--quiet", "--ff-only"])?;
    if o.ok {
        return Ok(Pull::Ok);
    }
    let e = o.stderr.to_lowercase();
    if e.contains("not possible to fast-forward")
        || e.contains("diverg")
        || e.contains("non-fast-forward")
    {
        return Ok(Pull::Diverged);
    }
    bail!("{}", o.last_err())
}

pub fn head(dir: &Path) -> Result<String> {
    must(Some(dir), &["rev-parse", "HEAD"])
}

/// Upstream commit, `None` when the branch has no upstream.
pub fn upstream_head(dir: &Path) -> Option<String> {
    run(Some(dir), &["rev-parse", "@{u}"])
        .ok()
        .filter(|o| o.ok)
        .map(|o| o.stdout.trim().to_string())
}

pub fn remote_url(dir: &Path) -> Option<String> {
    run(Some(dir), &["remote", "get-url", "origin"])
        .ok()
        .filter(|o| o.ok)
        .map(|o| o.stdout.trim().to_string())
}

pub fn stash_push(dir: &Path) -> Result<()> {
    must(
        Some(dir),
        &["stash", "push", "--quiet", "-u", "-m", "code-sync"],
    )
    .map(drop)
}

pub fn stash_pop(dir: &Path) -> Result<()> {
    must(Some(dir), &["stash", "pop", "--quiet"]).map(drop)
}

/// `git log --oneline old..new`, one line per commit.
pub fn log_range(dir: &Path, old: &str, new: &str) -> Vec<String> {
    must(
        Some(dir),
        &[
            "log",
            "--oneline",
            "--no-decorate",
            &format!("{old}..{new}"),
        ],
    )
    .map(|s| s.lines().map(str::to_string).collect())
    .unwrap_or_default()
}

pub fn is_repo(dir: &Path) -> bool {
    dir.join(".git").exists()
}

/// Plain `git push` of the current branch to its upstream: never `--force`, never tags.
pub fn push(dir: &Path) -> Result<()> {
    must(Some(dir), &["push", "--quiet"]).map(drop)
}
