//! GitHub: URL parsing, token lookup, REST listing with pagination.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::config::Filters;

pub const API: &str = "https://api.github.com";

/// What a user typed to `add <url>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub host: String,
    pub owner: String,
    /// `None` for an owner (user/org) URL.
    pub repo: Option<String>,
}

impl Target {
    pub fn is_github(&self) -> bool {
        self.host == "github.com"
    }
    /// Served by the GitHub API: `github.com` and `github.com-work` style SSH host aliases.
    pub fn github_api(&self) -> bool {
        self.host.starts_with("github.com")
    }
    pub fn https_url(&self) -> String {
        match &self.repo {
            Some(r) => format!("https://{}/{}/{}", self.host, self.owner, r),
            None => format!("https://{}/{}", self.host, self.owner),
        }
    }
    pub fn ssh_url(&self) -> Option<String> {
        self.repo
            .as_ref()
            .map(|r| format!("git@{}:{}/{}.git", self.host, self.owner, r))
    }
}

/// Accepts `https://host/owner`, `https://host/owner/repo[.git]`, `git@host:owner/repo.git`,
/// `ssh://git@host/owner/repo.git`, `host/owner/repo`.
pub fn parse_url(s: &str) -> Result<Target> {
    let s = s.trim().trim_end_matches('/');
    let rest = if let Some(r) = s.strip_prefix("git@") {
        r.replacen(':', "/", 1)
    } else if let Some((_, r)) = s.split_once("://") {
        r.trim_start_matches("git@").to_string()
    } else {
        s.to_string()
    };
    let mut parts = rest.split('/').filter(|p| !p.is_empty());
    let host = parts.next().unwrap_or_default().to_lowercase();
    let owner = parts.next().unwrap_or_default().to_string();
    let repo = parts.next().map(|r| r.trim_end_matches(".git").to_string());
    if host.is_empty() || !host.contains('.') || owner.is_empty() {
        bail!("{s:?}: expected https://host/owner or https://host/owner/repo");
    }
    if parts.next().is_some() {
        bail!("{s:?}: too many path segments for an owner or repo URL");
    }
    Ok(Target { host, owner, repo })
}

/// `GITHUB_TOKEN`, `GH_TOKEN`, then `gh auth token` when `gh` exists. Never stored.
/// `CODE_SYNC_OFFLINE` set: no request that a command can do without (tests, air-gapped runs).
pub fn offline() -> bool {
    std::env::var_os("CODE_SYNC_OFFLINE").is_some()
}

/// `GET /repos/{owner}/{repo}` for a repo URL, `None` offline, for another host, or when the
/// request fails (private repo without a token, no network, rate limit): best effort.
pub fn meta(url: &str, token: Option<&str>) -> Option<RepoInfo> {
    if offline() {
        return None;
    }
    let t = parse_url(url).ok().filter(Target::github_api)?;
    repo(&t.owner, t.repo.as_deref()?, token).ok()
}

/// A single repo's GitHub metadata into its entry: what a listing gives the listed ones.
pub fn fetch_meta(r: &mut crate::config::Repo, token: Option<&str>) -> bool {
    match meta(&r.url, token) {
        Some(a) => {
            r.apply_meta(&a);
            true
        }
        None => false,
    }
}

pub fn token() -> Option<String> {
    for k in ["GITHUB_TOKEN", "GH_TOKEN"] {
        if let Ok(v) = std::env::var(k)
            && !v.trim().is_empty()
        {
            return Some(v.trim().to_string());
        }
    }
    let o = std::process::Command::new("gh")
        .args(["auth", "token"])
        .output()
        .ok()?;
    let t = String::from_utf8_lossy(&o.stdout).trim().to_string();
    (o.status.success() && !t.is_empty()).then_some(t)
}

pub const TOKEN_HINT: &str = "token lookup order: $GITHUB_TOKEN, $GH_TOKEN, `gh auth token`";

#[derive(Debug, Clone, Deserialize)]
pub struct Owner {
    pub login: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApiRepo {
    pub name: String,
    pub html_url: String,
    pub clone_url: String,
    pub ssh_url: String,
    #[serde(default)]
    pub default_branch: Option<String>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub fork: bool,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub pushed_at: Option<String>,
    pub owner: Owner,
}

/// An owner as `GET /users/{login}` returns it (organizations too), plus its full listing.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct OwnerInfo {
    pub login: String,
    /// `User` or `Organization`.
    #[serde(default, rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub public_repos: u64,
    #[serde(default)]
    pub followers: u64,
    #[serde(default)]
    pub following: u64,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub company: Option<String>,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub blog: Option<String>,
    /// A user's `bio`; an organization has `description`.
    #[serde(default)]
    pub bio: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// Every repo the owner lists, forks and archived included (`list_owner`).
    #[serde(skip)]
    pub repos: Vec<ApiRepo>,
}

/// The owner and everything it lists: two requests plus one per 100 repos.
pub fn owner(login: &str, token: Option<&str>) -> Result<OwnerInfo> {
    let r = get(&format!("{API}/users/{login}"), token)?;
    if r.status != 200 {
        return Err(fail(r.status, &format!("owner {login}"), token));
    }
    let mut o: OwnerInfo = serde_json::from_str(&r.body)?;
    let all = Filters {
        include_archived: true,
        include_forks: true,
    };
    o.repos = list_owner(login, token, all)?.0;
    Ok(o)
}

/// One repo as `GET /repos/{owner}/{repo}` returns it: what `info` shows for a GitHub repo.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct RepoInfo {
    pub name: String,
    pub html_url: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub default_branch: Option<String>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub fork: bool,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub pushed_at: Option<String>,
    #[serde(default)]
    pub stargazers_count: u64,
    #[serde(default)]
    pub forks_count: u64,
    /// Issues and pull requests together: GitHub does not split the number.
    #[serde(default)]
    pub open_issues_count: u64,
    #[serde(default)]
    pub subscribers_count: u64,
    #[serde(default)]
    pub license: Option<License>,
    /// Filled by `repo_counts`, not by the repo endpoint.
    #[serde(default)]
    pub releases: Option<usize>,
    #[serde(default)]
    pub contributors: Option<usize>,
    #[serde(default)]
    pub commits: Option<usize>,
    #[serde(default)]
    pub recent: Option<usize>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct License {
    #[serde(default)]
    pub spdx_id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
}

pub fn repo(owner: &str, name: &str, token: Option<&str>) -> Result<RepoInfo> {
    let r = get(&format!("{API}/repos/{owner}/{name}"), token)?;
    if r.status != 200 {
        return Err(fail(r.status, &format!("repo {owner}/{name}"), token));
    }
    Ok(serde_json::from_str(&r.body)?)
}

/// `Link: ...; rel="last"` → that page number.
pub fn last_page(link: &str) -> Option<usize> {
    let part = link.split(',').find(|p| p.contains("rel=\"last\""))?;
    // `?page=` or `&page=`, not the `page=` inside `per_page=`
    let (i, _) = part
        .match_indices("page=")
        .find(|(i, _)| matches!(part.as_bytes().get(i.wrapping_sub(1)), Some(b'?' | b'&')))?;
    part[i + 5..]
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

/// How many items a list endpoint has: one item per page, the `rel="last"` page number is
/// the count; no `Link` means the single page holds them all (0 or 1). `None` on any error
/// (contributors of a very large repo come back 403, for one).
pub fn count(path: &str, token: Option<&str>) -> Option<usize> {
    let sep = if path.contains('?') { '&' } else { '?' };
    let r = get(&format!("{API}{path}{sep}per_page=1"), token).ok()?;
    if r.status != 200 {
        return None;
    }
    match r.last {
        Some(n) => Some(n),
        None => serde_json::from_str::<Vec<serde_json::Value>>(&r.body)
            .ok()
            .map(|v| v.len()),
    }
}

/// Four more requests: releases, contributors, commits on the default branch, and the
/// commits there in the last `days`.
pub fn repo_counts(info: &mut RepoInfo, owner: &str, days: u32, token: Option<&str>) {
    let base = format!("/repos/{owner}/{}", info.name);
    info.releases = count(&format!("{base}/releases"), token);
    info.contributors = count(&format!("{base}/contributors?anon=1"), token);
    let branch = info.default_branch.clone().unwrap_or_default();
    info.commits = count(&format!("{base}/commits?sha={branch}"), token);
    let since = (jiff::Timestamp::now() - jiff::Span::new().hours(i64::from(days) * 24))
        .strftime("%Y-%m-%dT%H:%M:%SZ")
        .to_string();
    info.recent = count(&format!("{base}/commits?sha={branch}&since={since}"), token);
}

/// `Link: <url>; rel="next", ...` → the next URL.
pub fn next_link(link: &str) -> Option<String> {
    link.split(',').find_map(|part| {
        let (url, rel) = part.split_once(';')?;
        rel.contains("rel=\"next\"")
            .then(|| url.trim().trim_matches(['<', '>']).to_string())
    })
}

pub fn parse_repos(json: &str) -> Result<Vec<ApiRepo>> {
    Ok(serde_json::from_str(json)?)
}

pub fn passes(f: Filters, r: &ApiRepo) -> bool {
    (f.include_archived || !r.archived) && (f.include_forks || !r.fork)
}

pub fn apply_filters(repos: Vec<ApiRepo>, f: Filters) -> Vec<ApiRepo> {
    repos.into_iter().filter(|r| passes(f, r)).collect()
}

/// What `refresh` hands `merge_listing` out of the owner's full listing: repos the group's
/// filters allow, the `keep` names (`--removed` offers them again although a filter may now
/// exclude them: `remove --forks` switched it off), and repos the group already holds, so a
/// fork kept by hand under `include_forks = false` is updated, not marked gone.
pub fn for_listing(
    all: Vec<ApiRepo>,
    f: Filters,
    keep: &[String],
    group: &crate::config::Group,
) -> Vec<ApiRepo> {
    all.into_iter()
        .filter(|a| {
            passes(f, a)
                || keep.contains(&a.name)
                || group
                    .repos
                    .iter()
                    .any(|r| r.url.eq_ignore_ascii_case(&a.html_url) || r.name == a.name)
        })
        .collect()
}

struct Resp {
    status: u16,
    body: String,
    next: Option<String>,
    /// Page number of `rel="last"`, when the header has one.
    last: Option<usize>,
}

fn get(url: &str, token: Option<&str>) -> Result<Resp> {
    let mut req = ureq::get(url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "code-sync");
    if let Some(t) = token {
        req = req.header("Authorization", &format!("Bearer {t}"));
    }
    let mut r = match req.call() {
        Ok(r) => r,
        Err(ureq::Error::StatusCode(code)) => {
            return Ok(Resp {
                status: code,
                body: String::new(),
                next: None,
                last: None,
            });
        }
        Err(e) => return Err(e).with_context(|| format!("GET {url}")),
    };
    let link = r
        .headers()
        .get("link")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let next = link.as_deref().and_then(next_link);
    let last = link.as_deref().and_then(last_page);
    let body = r.body_mut().read_to_string()?;
    Ok(Resp {
        status: r.status().as_u16(),
        body,
        next,
        last,
    })
}

fn fail(status: u16, what: &str, token: Option<&str>) -> anyhow::Error {
    match status {
        401 | 403 | 404 if token.is_none() => {
            anyhow::anyhow!("{what}: HTTP {status} without a token; {TOKEN_HINT}")
        }
        404 => anyhow::anyhow!(
            "{what}: HTTP 404 (no such repo, or private and the token is another account's)"
        ),
        _ => anyhow::anyhow!("{what}: HTTP {status}"),
    }
}

/// Follow `Link: rel="next"` and concatenate pages.
fn get_all(url: &str, token: Option<&str>) -> Result<(u16, Vec<ApiRepo>)> {
    let mut out = vec![];
    let mut next = Some(url.to_string());
    while let Some(u) = next {
        let r = get(&u, token)?;
        if r.status != 200 {
            return Ok((r.status, out));
        }
        out.extend(parse_repos(&r.body)?);
        next = r.next;
    }
    Ok((200, out))
}

fn with_page(path: &str) -> String {
    let sep = if path.contains('?') { '&' } else { '?' };
    format!("{API}{path}{sep}per_page=100")
}

/// Repos of an org (tried first) or a user. Returns the repos and whether it was an org.
pub fn list_owner(owner: &str, token: Option<&str>, f: Filters) -> Result<(Vec<ApiRepo>, bool)> {
    let (st, repos) = get_all(&with_page(&format!("/orgs/{owner}/repos?type=all")), token)?;
    if st == 200 {
        return Ok((apply_filters(repos, f), true));
    }
    let (st, repos) = get_all(&with_page(&format!("/users/{owner}/repos")), token)?;
    if st != 200 {
        return Err(fail(st, &format!("list repos of {owner}"), token));
    }
    Ok((apply_filters(repos, f), false))
}

/// Authenticated user's login and org logins.
pub fn mine(token: &str) -> Result<(String, Vec<String>)> {
    let r = get(&format!("{API}/user"), Some(token))?;
    if r.status != 200 {
        return Err(fail(r.status, "GET /user", Some(token)));
    }
    let me: Owner = serde_json::from_str(&r.body)?;
    let r = get(&with_page("/user/orgs"), Some(token))?;
    if r.status != 200 {
        return Err(fail(r.status, "GET /user/orgs", Some(token)));
    }
    let orgs: Vec<Owner> = serde_json::from_str(&r.body)?;
    Ok((me.login, orgs.into_iter().map(|o| o.login).collect()))
}

/// Own repos (`affiliation=owner`).
pub fn list_mine(token: &str, f: Filters) -> Result<Vec<ApiRepo>> {
    let (st, repos) = get_all(&with_page("/user/repos?affiliation=owner"), Some(token))?;
    if st != 200 {
        return Err(fail(st, "GET /user/repos", Some(token)));
    }
    Ok(apply_filters(repos, f))
}

/// `{host}` `{owner}` `{repo}` placeholders, plus `{kind}`: `archived`, `forks` or nothing
/// for a plain repo (its empty segment collapses, so `{owner}/{kind}/{repo}` is `owner/repo`).
pub fn repo_path(
    structure: &str,
    host: &str,
    owner: &str,
    repo: &str,
    archived: bool,
    fork: bool,
) -> String {
    let kind = if archived {
        "archived"
    } else if fork {
        "forks"
    } else {
        ""
    };
    structure
        .replace("{host}", host)
        .replace("{owner}", owner)
        .replace("{repo}", repo)
        .replace("{kind}", kind)
        .split('/')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

/// Merge an API listing into a group: new repos appended (`sync` as given, state `new`),
/// known repos refreshed (`pushed_at`, `archived`, `default_branch`, `description`),
/// repos no longer listed set to `gone`. Returns the names of the new repos.
pub fn merge_listing(
    group: &mut crate::config::Group,
    listed: &[ApiRepo],
    structure: &str,
    sync_new: bool,
) -> Vec<String> {
    use crate::config::{Repo, State};
    let mut new = vec![];
    for a in listed {
        let short = a.description.clone().unwrap_or_default();
        // by URL, so a repo renamed with `set --name` is still the same repo
        match group
            .repos
            .iter_mut()
            .find(|r| r.url.eq_ignore_ascii_case(&a.html_url) || r.name == a.name)
        {
            Some(r) => {
                r.pushed_at = a.pushed_at.clone();
                r.archived = a.archived;
                r.fork = a.fork;
                r.default_branch = a.default_branch.clone();
                r.ssh_url = Some(a.ssh_url.clone());
                if !r.description_custom {
                    r.description.short = short;
                }
                if r.state == State::Gone {
                    r.state = if r.update_hash.is_some() {
                        State::Behind
                    } else {
                        State::New
                    };
                }
                if let (Some(p), Some(u)) = (&r.pushed_at, &r.updated_at)
                    && p > u
                    && r.state == State::UpToDate
                {
                    r.state = State::Behind;
                }
            }
            None if group.removed.contains(&a.name) => {}
            None => {
                let path = repo_path(
                    structure,
                    "github.com",
                    &a.owner.login,
                    &a.name,
                    a.archived,
                    a.fork,
                );
                let mut r = Repo::new(&a.name, &a.html_url, &path);
                r.ssh_url = Some(a.ssh_url.clone());
                r.sync = sync_new;
                r.default_branch = a.default_branch.clone();
                r.archived = a.archived;
                r.fork = a.fork;
                r.pushed_at = a.pushed_at.clone();
                r.description.short = short;
                new.push(a.name.clone());
                group.repos.push(r);
            }
        }
    }
    for r in &mut group.repos {
        if !listed
            .iter()
            .any(|a| r.url.eq_ignore_ascii_case(&a.html_url) || a.name == r.name)
        {
            r.state = State::Gone;
        }
    }
    group.listed_at = Some(crate::now());
    new
}
