//! Global settings (`~/.config/code-sync/settings.toml`) and workspace file
//! (`code-sync.toml`): structs, lookup, precedence merge, atomic save.
//!
//! Either file may be JSON or TOML; the extension decides and a file is
//! written back in the format it was read from.

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::{Path, PathBuf};

pub const WS_BASENAME: &str = "code-sync";
pub const GLOBAL_BASENAME: &str = "settings";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Json,
    Toml,
}

impl Format {
    pub fn from_path(p: &Path) -> Result<Format> {
        match p.extension().and_then(|e| e.to_str()) {
            Some("json") => Ok(Format::Json),
            Some("toml") => Ok(Format::Toml),
            _ => bail!("{}: config file must end in .json or .toml", p.display()),
        }
    }
    pub fn ext(self) -> &'static str {
        match self {
            Format::Json => "json",
            Format::Toml => "toml",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum, Default)]
#[serde(rename_all = "lowercase")]
pub enum Auth {
    #[default]
    Https,
    Ssh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum, Default)]
#[serde(rename_all = "lowercase")]
pub enum SyncMode {
    #[default]
    Pull,
    Fetch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum, Default)]
#[serde(rename_all = "lowercase")]
pub enum OnDirty {
    #[default]
    Fetch,
    Stash,
    Skip,
}

impl OnDirty {
    pub const ALL: [OnDirty; 3] = [OnDirty::Fetch, OnDirty::Stash, OnDirty::Skip];
    pub fn label(self) -> &'static str {
        match self {
            OnDirty::Fetch => "fetch only (default)",
            OnDirty::Stash => "stash, pull, pop",
            OnDirty::Skip => "skip",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            OnDirty::Fetch => "fetch",
            OnDirty::Stash => "stash",
            OnDirty::Skip => "skip",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, clap::ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    #[default]
    New,
    UpToDate,
    /// Level with upstream apart from local commits not pushed yet.
    Ahead,
    /// Upstream moved, the branch was left alone (fetch mode, dirty + fetch, or `refresh`
    /// saw a newer `pushed_at`). Files from before 2026-10 say `needs-update`.
    #[serde(alias = "needs-update")]
    Behind,
    /// Legacy: the working tree used to be a state. Mapped to `up-to-date` + `dirty = true`
    /// when a file is loaded; never written again.
    #[value(skip)]
    Dirty,
    Diverged,
    Missing,
    Gone,
    Error,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::New => "new",
            State::UpToDate => "up-to-date",
            State::Ahead => "ahead",
            State::Behind => "behind",
            State::Dirty => "dirty",
            State::Diverged => "diverged",
            State::Missing => "missing",
            State::Gone => "gone",
            State::Error => "error",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CloneOpts {
    #[serde(default)]
    pub depth: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Filters {
    #[serde(default)]
    pub include_archived: bool,
    #[serde(default)]
    pub include_forks: bool,
}

/// Days that make `info` call a repo active (last push within `active_days`), quiet (within
/// `quiet_days`) or stale. `active_days` is also the window of the recent-commit count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activity {
    #[serde(default = "ninety")]
    pub active_days: u32,
    #[serde(default = "year")]
    pub quiet_days: u32,
}

fn ninety() -> u32 {
    90
}
fn year() -> u32 {
    365
}

impl Default for Activity {
    fn default() -> Self {
        Activity {
            active_days: 90,
            quiet_days: 365,
        }
    }
}

/// Overridable knobs. Every field optional so the same struct serves as
/// built-in defaults, global defaults, and workspace overrides.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Opts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<Format>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<Auth>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structure: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrency: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_mode: Option<SyncMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_dirty: Option<OnDirty>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clone: Option<CloneOpts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filters: Option<Filters>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<Activity>,
    /// Event log file: unset = `<workspace file>.log` next to the workspace file, `""` = off,
    /// a relative path counts from the workspace file's folder. Read from the workspace file
    /// only (the library logs without the global settings at hand).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<String>,
}

impl Opts {
    /// `self` wins over `base` field by field.
    pub fn over(self, base: &Opts) -> Opts {
        Opts {
            format: self.format.or(base.format),
            auth: self.auth.or(base.auth),
            structure: self.structure.or_else(|| base.structure.clone()),
            concurrency: self.concurrency.or(base.concurrency),
            sync_mode: self.sync_mode.or(base.sync_mode),
            on_dirty: self.on_dirty.or(base.on_dirty),
            clone: self.clone.or(base.clone),
            filters: self.filters.or(base.filters),
            activity: self.activity.or(base.activity),
            log: self.log.or_else(|| base.log.clone()),
        }
    }
    pub fn builtin() -> Opts {
        Opts {
            format: Some(Format::Toml),
            auth: Some(Auth::Https),
            structure: Some("{owner}/{kind}/{repo}".into()),
            concurrency: Some(4),
            sync_mode: Some(SyncMode::Pull),
            on_dirty: Some(OnDirty::Fetch),
            clone: Some(CloneOpts::default()),
            filters: Some(Filters::default()),
            activity: Some(Activity::default()),
            log: None,
        }
    }
    // Getters for a fully merged Opts (every field Some after `.over(&builtin())`).
    pub fn format(&self) -> Format {
        self.format.unwrap_or(Format::Toml)
    }
    pub fn auth(&self) -> Auth {
        self.auth.unwrap_or_default()
    }
    pub fn structure(&self) -> &str {
        self.structure.as_deref().unwrap_or("{owner}/{kind}/{repo}")
    }
    pub fn concurrency(&self) -> usize {
        self.concurrency.unwrap_or(4).clamp(1, 32)
    }
    pub fn sync_mode(&self) -> SyncMode {
        self.sync_mode.unwrap_or_default()
    }
    pub fn on_dirty(&self) -> OnDirty {
        self.on_dirty.unwrap_or_default()
    }
    pub fn clone_opts(&self) -> CloneOpts {
        self.clone.unwrap_or_default()
    }
    pub fn filters(&self) -> Filters {
        self.filters.unwrap_or_default()
    }
    pub fn activity(&self) -> Activity {
        self.activity.unwrap_or_default()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Global {
    #[serde(default = "one")]
    pub version: u32,
    #[serde(default)]
    pub defaults: Opts,
    #[serde(default)]
    pub workspaces: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_workspace: Option<PathBuf>,
    /// Short id per registry entry (`"/path/to/lab.toml" = "l1"`), stored so an id never
    /// changes under a user: a removed workspace leaves a gap, `workspace renumber` closes it.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub ids: std::collections::BTreeMap<String, String>,
}

impl Global {
    /// Give every registry entry without an id the next free one for its letter (the name's
    /// first letter, lowercased, `x` when not a letter or digit; `s1`, `s2`, ...), drop ids of
    /// entries no longer registered. True when something changed and the file should be saved.
    pub fn assign_ids(&mut self) -> bool {
        let keys: Vec<String> = self
            .workspaces
            .iter()
            .map(|w| w.to_string_lossy().to_string())
            .collect();
        let before = self.ids.len();
        self.ids.retain(|k, _| keys.contains(k));
        let mut changed = self.ids.len() != before;
        for (w, key) in self.workspaces.iter().zip(&keys) {
            if self.ids.contains_key(key) {
                continue;
            }
            let c = registry_name(w)
                .chars()
                .next()
                .map(|c| c.to_ascii_lowercase())
                .filter(char::is_ascii_alphanumeric)
                .unwrap_or('x');
            let next = self
                .ids
                .values()
                .filter_map(|id| id.strip_prefix(c)?.parse::<usize>().ok())
                .max()
                .unwrap_or(0)
                + 1;
            self.ids.insert(key.clone(), format!("{c}{next}"));
            changed = true;
        }
        changed
    }
    /// Start over: ids in registry order with no gaps (`workspace renumber`).
    pub fn renumber_ids(&mut self) {
        self.ids.clear();
        self.assign_ids();
    }
}

/// Schema version written into every file; `update` rewrites older files.
pub const VERSION: u32 = 1;

fn one() -> u32 {
    VERSION
}
fn is_false(b: &bool) -> bool {
    !*b
}
fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    GithubUser,
    GithubOrg,
    GithubMine,
    Single,
    Dir,
}

impl Kind {
    /// The file's spelling: `github-org`, `github-user`, `github-mine`, `single`, `dir`.
    pub fn name(self) -> &'static str {
        match self {
            Kind::GithubUser => "github-user",
            Kind::GithubOrg => "github-org",
            Kind::GithubMine => "github-mine",
            Kind::Single => "single",
            Kind::Dir => "dir",
        }
    }
    pub fn is_listed(self) -> bool {
        matches!(self, Kind::GithubUser | Kind::GithubOrg | Kind::GithubMine)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Description {
    #[serde(default)]
    pub short: String,
    #[serde(default)]
    pub long: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Repo {
    pub name: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<Auth>,
    pub sync: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_dirty: Option<OnDirty>,
    /// `git submodule update --init --recursive` after this repo is cloned or pulled. Always
    /// written, so a file from before the key gets `submodules = true` on its next save.
    #[serde(default = "yes")]
    pub submodules: bool,
    /// This repo's own active / quiet thresholds for `info`; unset = the workspace's / global.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<Activity>,
    pub path: String,
    /// Your own short handle; accepted wherever a name or path is (`sync`, `move`, `list`...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nickname: Option<String>,
    /// Your own label; `list` sorts by it first and the label selects every repo in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// `description.short` was set by hand: `refresh` leaves it alone.
    #[serde(default, skip_serializing_if = "is_false")]
    pub description_custom: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_branch: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub archived: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub fork: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pushed_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_hash: Option<String>,
    /// Committer date of HEAD (`git log -1 %cI`) as of the last sync or `add` from a folder:
    /// the `local commit` column of `list`, no git needed to show it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub committed_at: Option<String>,
    #[serde(default)]
    pub state: State,
    /// Working tree at the last sync: uncommitted changes (staged, unstaged or untracked).
    /// The other axis of `state`, which is the relation to upstream.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dirty: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Description::is_empty")]
    pub description: Description,
}

impl Description {
    pub fn is_empty(&self) -> bool {
        self.short.is_empty() && self.long.is_empty()
    }
}

impl Repo {
    /// What GitHub says about the repo, as a listing or `GET /repos/{owner}/{repo}` gives it;
    /// a custom description stays.
    pub fn apply_meta(&mut self, a: &crate::github::RepoInfo) {
        self.fork = a.fork;
        self.archived = a.archived;
        self.default_branch = a.default_branch.clone();
        self.pushed_at = a.pushed_at.clone();
        if !self.description_custom {
            self.description.short = a.description.clone().unwrap_or_default();
        }
    }

    pub fn new(name: &str, url: &str, path: &str) -> Repo {
        Repo {
            name: name.into(),
            url: url.into(),
            ssh_url: None,
            auth: None,
            sync: true,
            on_dirty: None,
            submodules: true,
            activity: None,
            path: path.into(),
            nickname: None,
            group: None,
            description_custom: false,
            default_branch: None,
            archived: false,
            fork: false,
            pushed_at: None,
            updated_at: None,
            update_hash: None,
            committed_at: None,
            state: State::New,
            dirty: false,
            error: None,
            description: Description::default(),
        }
    }
    /// The name the owner lists this repo under: the last segment of its URL. This is what the
    /// group's `removed` list holds, so `set --name` never affects it.
    pub fn upstream_name(&self) -> String {
        self.url
            .trim_end_matches('/')
            .trim_end_matches(".git")
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.name)
            .to_string()
    }
    /// `fork`, `archived`, `archived fork` or `-`: what GitHub says the repo is.
    pub fn kind_label(&self) -> &'static str {
        match (self.archived, self.fork) {
            (true, true) => "archived fork",
            (true, false) => "archived",
            (false, true) => "fork",
            (false, false) => "-",
        }
    }
    pub fn hash8(&self) -> &str {
        self.update_hash
            .as_deref()
            .map(|h| &h[..h.len().min(8)])
            .unwrap_or("-")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Group {
    pub url: String,
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listed_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filters: Option<Filters>,
    /// Names dropped by `remove`; a listing skips them until `refresh --removed`.
    /// ponytail: flat name list, no date or reason; a struct if anyone asks why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
    #[serde(default)]
    pub repos: Vec<Repo>,
}

/// Sort order of `list` and the dashboard; `File` keeps the workspace order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum, Default)]
#[serde(rename_all = "lowercase")]
pub enum Order {
    #[default]
    Group,
    Name,
    Nickname,
    State,
    Synced,
    Commit,
    Path,
    Url,
    File,
}

impl Order {
    pub const ALL: [Order; 9] = [
        Order::Group,
        Order::Name,
        Order::Nickname,
        Order::State,
        Order::Synced,
        Order::Commit,
        Order::Path,
        Order::Url,
        Order::File,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Order::Group => "group",
            Order::Name => "name",
            Order::Nickname => "nickname",
            Order::State => "state",
            Order::Synced => "synced",
            Order::Commit => "commit",
            Order::Path => "path",
            Order::Url => "url",
            Order::File => "file",
        }
    }
    /// Stable sort, so ties keep the file order; `File` sorts nothing.
    pub fn sort(self, rows: &mut [&Repo]) {
        if self == Order::File {
            return;
        }
        rows.sort_by_cached_key(|r| match self {
            // grouped rows first, in group order, then by name; ungrouped last
            Order::Group => match &r.group {
                Some(g) => format!("0{}\n{}", g.to_lowercase(), r.name.to_lowercase()),
                None => format!("1{}", r.name.to_lowercase()),
            },
            Order::Name => r.name.to_lowercase(),
            Order::Nickname => r.nickname.as_deref().unwrap_or("").to_lowercase(),
            Order::State => r.state.name().to_string(),
            Order::Synced => r.updated_at.clone().unwrap_or_default(),
            Order::Commit => r.committed_at.clone().unwrap_or_default(),
            Order::Path => r.path.to_lowercase(),
            Order::Url => r.url.to_lowercase(),
            Order::File => String::new(),
        });
    }
}

/// Column order shared by `list` and the dashboard: change it here and both follow. `list`
/// prints every column it can fill from the file (`TUI_ONLY` ones need `git status`); the
/// dashboard shows all but `OPT_IN` until `C` changes it.
pub const COLUMNS: [&str; 16] = [
    "group",
    "name",
    "nickname",
    "branch",
    "+/-",
    "changes",
    "hash",
    "dirty",
    "state",
    "verdict",
    "tree",
    "synced",
    "commit",
    "path",
    "url",
    "description",
];
pub const TUI_ONLY: [&str; 5] = ["branch", "+/-", "changes", "hash", "dirty"];
pub const OPT_IN: [&str; 3] = ["path", "url", "description"];

/// Header text for a column.
pub fn column_label(c: &str) -> &str {
    match c {
        "synced" => "last synced",
        "commit" => "local commit",
        c => c,
    }
}

/// `2026-10-10 14:05`: an ISO stamp cut to the minute.
pub fn minute(iso: &str) -> String {
    iso[..iso.len().min(16)].replace('T', " ")
}

/// A column's value from the file alone (`-` when unset); `TUI_ONLY` git columns give `""`.
pub fn cell(r: &Repo, c: &str) -> String {
    let dash = |s: &Option<String>| s.clone().unwrap_or("-".into());
    match c {
        "state" => r.state.name().into(),
        // the tree as of the last sync; nothing known before the first one
        "tree" => match (r.updated_at.is_some(), r.dirty) {
            (false, _) => "-".into(),
            (true, true) => "dirty".into(),
            (true, false) => "clean".into(),
        },
        "synced" => dash(&r.updated_at),
        "commit" => r.committed_at.as_deref().map(minute).unwrap_or("-".into()),
        "group" => dash(&r.group),
        "name" => r.name.clone(),
        "nickname" => dash(&r.nickname),
        "path" => r.path.clone(),
        "url" => r.url.clone(),
        "hash" => r.hash8().into(),
        "description" => r.description.short.clone(),
        _ => String::new(),
    }
}

/// Dashboard preferences (`C` in the TUI), kept in the workspace file under `[tui]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tui {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<Order>,
    /// Visible columns in display order; empty means the default set.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
}

impl Tui {
    pub fn is_empty(&self) -> bool {
        *self == Tui::default()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceFile {
    #[serde(default = "one")]
    pub version: u32,
    #[serde(default = "dot")]
    pub root: String,
    #[serde(flatten)]
    pub opts: Opts,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_synced: Option<String>,
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default, skip_serializing_if = "Tui::is_empty")]
    pub tui: Tui,
}

fn dot() -> String {
    ".".into()
}

impl Default for WorkspaceFile {
    fn default() -> Self {
        WorkspaceFile {
            version: VERSION,
            root: dot(),
            opts: Opts::default(),
            last_synced: None,
            groups: vec![],
            tui: Tui::default(),
        }
    }
}

/// A loaded workspace: where its file lives plus its contents.
#[derive(Debug, Clone)]
pub struct Workspace {
    pub file: PathBuf,
    pub data: WorkspaceFile,
}

impl Workspace {
    pub fn load(file: &Path) -> Result<Workspace> {
        let mut ws = Workspace {
            file: file.to_path_buf(),
            data: load(file)?,
        };
        // files from before the two-axis state: `dirty` was a state, now it is the tree flag
        for r in ws.repos_mut().filter(|r| r.state == State::Dirty) {
            r.state = State::UpToDate;
            r.dirty = true;
        }
        Ok(ws)
    }
    pub fn create(dir: &Path, format: Format) -> Workspace {
        Self::create_at(&dir.join(format!("{WS_BASENAME}.{}", format.ext())), dir)
    }
    /// New workspace file at `file` whose repos live under `root` (absolute when not next to the file).
    pub fn create_at(file: &Path, root: &Path) -> Workspace {
        let mut data = WorkspaceFile::default();
        if file.parent() != Some(root) {
            data.root = root.to_string_lossy().to_string();
        }
        Workspace {
            file: file.to_path_buf(),
            data,
        }
    }
    pub fn save(&self) -> Result<()> {
        save(&self.file, &self.data)
    }
    /// Directory the repo paths are relative to.
    pub fn root(&self) -> PathBuf {
        let dir = self.file.parent().unwrap_or(Path::new("."));
        if self.data.root == "." {
            dir.to_path_buf()
        } else {
            dir.join(&self.data.root)
        }
    }
    /// A repo's row in the default `list` order: the number `info`, `set`, `sync` take, the
    /// `no.` column shows; 0 for an unknown path.
    pub fn list_no(&self, path: &str) -> usize {
        let mut rows: Vec<&Repo> = self.repos().collect();
        Order::Group.sort(&mut rows);
        rows.iter()
            .position(|x| x.path == path)
            .map_or(0, |i| i + 1)
    }
    pub fn repo_dir(&self, r: &Repo) -> PathBuf {
        self.root().join(&r.path)
    }
    pub fn format(&self) -> Format {
        Format::from_path(&self.file).unwrap_or(Format::Toml)
    }
    /// `code-sync.history.json` next to a local file, `<name>.history.json` for a global one.
    pub fn history_file(&self) -> PathBuf {
        self.file.with_extension("history.json")
    }
    /// The event log: `<file stem>.log` next to the workspace file unless the file's `log`
    /// key says otherwise (`""` turns it off, a relative path counts from the file's folder).
    pub fn log_file(&self) -> Option<PathBuf> {
        match self.data.opts.log.as_deref() {
            None => Some(self.file.with_extension("log")),
            Some("") => None,
            Some(p) => Some(
                self.file
                    .parent()
                    .map(|d| d.join(p))
                    .unwrap_or_else(|| PathBuf::from(p)),
            ),
        }
    }
    pub fn log(&self, kind: &str, msg: &str) {
        crate::log::event(self.log_file().as_deref(), kind, msg);
    }
    /// Effective options: workspace over global over built-in.
    pub fn opts(&self, global: &Global) -> Opts {
        self.data
            .opts
            .clone()
            .over(&global.defaults)
            .over(&Opts::builtin())
    }
    /// The repo a word on the command line means: by name first, then nickname, then path.
    pub fn find_repo(&self, n: &str) -> Option<&Repo> {
        self.repos()
            .find(|r| r.name == n)
            .or_else(|| self.repos().find(|r| r.nickname.as_deref() == Some(n)))
            .or_else(|| self.repos().find(|r| r.path == n))
    }
    /// Paths of the repos the words mean: `find_repo` each, else a group label (every repo
    /// in it); an unknown word is an error.
    pub fn resolve_repos(&self, names: &[String]) -> Result<Vec<String>> {
        let mut out = vec![];
        for n in names {
            if let Some(r) = self.find_repo(n) {
                out.push(r.path.clone());
                continue;
            }
            let in_group: Vec<String> = self
                .repos()
                .filter(|r| r.group.as_deref() == Some(n))
                .map(|r| r.path.clone())
                .collect();
            if in_group.is_empty() {
                bail!("unknown repo or group {n:?}");
            }
            out.extend(in_group);
        }
        Ok(out)
    }
    pub fn repos(&self) -> impl Iterator<Item = &Repo> {
        self.data.groups.iter().flat_map(|g| g.repos.iter())
    }
    pub fn repos_mut(&mut self) -> impl Iterator<Item = &mut Repo> {
        self.data.groups.iter_mut().flat_map(|g| g.repos.iter_mut())
    }
    pub fn repo_count(&self) -> usize {
        self.repos().count()
    }
    /// `path` is the unique key of a repo inside a workspace (names can repeat across owners).
    pub fn find_repo_mut(&mut self, path: &str) -> Option<&mut Repo> {
        self.repos_mut().find(|r| r.path == path)
    }
    /// Move repos that another group already holds under the same URL into group `url`
    /// (a `single` repo later covered by its owner's listing). Empty groups are dropped.
    pub fn absorb_duplicates(&mut self, url: &str) {
        let Some(gi) = self.data.groups.iter().position(|g| g.url == url) else {
            return;
        };
        let urls: Vec<String> = self.data.groups[gi]
            .repos
            .iter()
            .map(|r| r.url.to_lowercase())
            .collect();
        let mut moved = vec![];
        for (i, g) in self.data.groups.iter_mut().enumerate() {
            if i != gi {
                let (dup, keep): (Vec<Repo>, Vec<Repo>) = g
                    .repos
                    .drain(..)
                    .partition(|r| urls.contains(&r.url.to_lowercase()));
                g.repos = keep;
                moved.extend(dup);
            }
        }
        for old in moved {
            if let Some(r) = self.data.groups[gi]
                .repos
                .iter_mut()
                .find(|r| r.url.eq_ignore_ascii_case(&old.url))
            {
                // keep the listing's metadata, the old entry's sync state and history
                let meta = r.clone();
                *r = Repo {
                    description: meta.description,
                    default_branch: meta.default_branch,
                    archived: meta.archived,
                    fork: meta.fork,
                    pushed_at: meta.pushed_at,
                    ssh_url: meta.ssh_url.or(old.ssh_url.clone()),
                    ..old
                };
            }
        }
        self.data
            .groups
            .retain(|g| !g.repos.is_empty() || g.kind.is_listed());
    }
    /// Group by URL, creating it when missing.
    pub fn group_mut(&mut self, url: &str, kind: Kind) -> &mut Group {
        if let Some(i) = self.data.groups.iter().position(|g| g.url == url) {
            return &mut self.data.groups[i];
        }
        self.data.groups.push(Group {
            url: url.into(),
            kind,
            listed_at: None,
            filters: None,
            removed: vec![],
            repos: vec![],
        });
        self.data.groups.last_mut().unwrap()
    }
}

// ---- files -----------------------------------------------------------------

pub fn load<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    let v = match Format::from_path(path)? {
        Format::Json => {
            serde_json::from_str(&text).with_context(|| format!("parse {}", path.display()))?
        }
        Format::Toml => {
            toml::from_str(&text).with_context(|| format!("parse {}", path.display()))?
        }
    };
    Ok(v)
}

/// Write `.tmp` next to the target, then rename over it.
pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let text = match Format::from_path(path)? {
        Format::Json => serde_json::to_string_pretty(value)? + "\n",
        Format::Toml => toml::to_string_pretty(value)?,
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).with_context(|| format!("create {}", d.display()))?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text).with_context(|| format!("write {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("rename to {}", path.display()))?;
    Ok(())
}

/// `<dir>/<base>.toml` or `.json`, preferring `prefer`; warns when both exist.
pub fn pick_file(dir: &Path, base: &str, prefer: Format) -> Option<PathBuf> {
    let other = if prefer == Format::Json {
        Format::Toml
    } else {
        Format::Json
    };
    let a = dir.join(format!("{base}.{}", prefer.ext()));
    let b = dir.join(format!("{base}.{}", other.ext()));
    match (a.is_file(), b.is_file()) {
        (true, true) => {
            eprintln!(
                "warning: both {} and {} exist; using {}",
                a.display(),
                b.display(),
                a.display()
            );
            Some(a)
        }
        (true, false) => Some(a),
        (false, true) => Some(b),
        _ => None,
    }
}

pub fn global_dir() -> PathBuf {
    match std::env::var_os("XDG_CONFIG_HOME") {
        Some(x) if !x.is_empty() => PathBuf::from(x),
        _ => std::env::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".config"),
    }
    .join(WS_BASENAME)
}

/// Existing global file, or the path a new one would get (`settings.toml`).
pub fn global_path() -> PathBuf {
    let dir = global_dir();
    pick_file(&dir, GLOBAL_BASENAME, Format::Toml).unwrap_or_else(|| dir.join("settings.toml"))
}

pub fn load_global() -> Result<Global> {
    let p = global_path();
    if p.is_file() {
        let mut g: Global = load(&p)?;
        // ids are handed out once and kept; a file from before they existed gets them now
        if g.assign_ids() {
            save_global(&g)?;
        }
        Ok(g)
    } else {
        Ok(Global {
            version: VERSION,
            ..Global::default()
        })
    }
}

pub fn save_global(g: &Global) -> Result<()> {
    save(&global_path(), g)
}

/// Where `init` (without `--local`) keeps workspace files: `<global_dir>/workspaces/`.
pub fn workspaces_dir() -> PathBuf {
    global_dir().join("workspaces")
}

/// Walk up from `start` to the nearest `code-sync.toml|json`.
pub fn find_workspace(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find_map(|d| pick_file(d, WS_BASENAME, Format::Toml))
}

/// Marker file inside `dir`, if any.
pub fn workspace_in(dir: &Path) -> Option<PathBuf> {
    pick_file(dir, WS_BASENAME, Format::Toml)
}

/// A registry entry is a workspace file; a directory (older registries) means its marker file.
pub fn registry_file(entry: &Path) -> Option<PathBuf> {
    if entry.is_dir() {
        workspace_in(entry)
    } else {
        Some(entry.to_path_buf())
    }
}

/// Short name a registry entry answers to with `-w`: the file stem for a global
/// workspace (`<name>.toml`), the folder name for a local `code-sync.toml` or a directory.
pub fn registry_name(entry: &Path) -> String {
    let stem = entry.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let folder = if entry.is_dir() || stem == WS_BASENAME {
        if entry.is_dir() {
            entry.file_name()
        } else {
            entry.parent().and_then(|p| p.file_name())
        }
    } else {
        None
    };
    folder.and_then(|f| f.to_str()).unwrap_or(stem).to_string()
}

/// The registered workspace whose root contains `cwd`; the deepest root when several do.
pub fn workspace_around(global: &Global, cwd: &Path) -> Option<PathBuf> {
    let cwd = cwd.canonicalize().ok()?;
    global
        .workspaces
        .iter()
        .filter_map(|w| {
            let f = registry_file(w)?;
            let root = Workspace::load(&f).ok()?.root().canonicalize().ok()?;
            cwd.starts_with(&root).then_some((root, f))
        })
        .max_by_key(|(root, _)| root.components().count())
        .map(|(_, f)| f)
}

/// The id of every registry entry, in registry order, from `Global::ids` (`r1`, `s1`, `s2`;
/// see `assign_ids`). An entry without one yet (a `Global` built in memory) is numbered on
/// the fly the same way, without touching the file.
pub fn registry_ids(global: &Global) -> Vec<String> {
    let mut g = global.clone();
    g.assign_ids();
    global
        .workspaces
        .iter()
        .map(|w| g.ids[&w.to_string_lossy().to_string()].clone())
        .collect()
}

/// Resolve the workspace file for a command.
/// `config` = `--config FILE`; `name` = `-w PATH|NAME|ID`; else walk up from cwd to a local
/// `code-sync.toml`, else the registered workspace whose root holds cwd (the deepest one), else
/// the default.
/// The workspace file a command uses: `--config`, `-w`, the tree `cwd` is in, else the default.
pub fn resolve(
    global: &Global,
    config: Option<&Path>,
    name: Option<&str>,
    cwd: &Path,
) -> Result<PathBuf> {
    match resolve_explicit(global, config, name, cwd)? {
        Some(f) => Ok(f),
        None => default_workspace(global).ok_or_else(no_workspace),
    }
}

/// The registry's default workspace file, when it exists.
pub fn default_workspace(global: &Global) -> Option<PathBuf> {
    global
        .default_workspace
        .as_ref()
        .and_then(|d| registry_file(d))
        .filter(|f| f.is_file())
}

pub fn no_workspace() -> anyhow::Error {
    anyhow!("no workspace here: run `code-sync init` (or `init --local`), or give `-w <workspace>`")
}

/// `resolve` without the default: `None` when only the registry's default (or a choice among
/// the registered workspaces) is left.
pub fn resolve_explicit(
    global: &Global,
    config: Option<&Path>,
    name: Option<&str>,
    cwd: &Path,
) -> Result<Option<PathBuf>> {
    if let Some(c) = config {
        return Ok(Some(c.to_path_buf()));
    }
    if let Some(n) = name {
        let p = Path::new(n);
        if p.is_dir() {
            return workspace_in(p)
                .map(Some)
                .ok_or_else(|| anyhow!("{}: no code-sync.toml or code-sync.json", n));
        }
        if p.is_file() {
            return Ok(Some(p.to_path_buf()));
        }
        let mut hits: Vec<&PathBuf> = global
            .workspaces
            .iter()
            .filter(|w| registry_name(w) == n || w.as_os_str() == n)
            .collect();
        if hits.is_empty() {
            // the short id (`s2`), a name taking precedence over it
            hits = global
                .workspaces
                .iter()
                .zip(registry_ids(global))
                .filter(|(_, id)| id == n)
                .map(|(w, _)| w)
                .collect();
        }
        return match hits.len() {
            1 => registry_file(hits[0])
                .map(Some)
                .ok_or_else(|| anyhow!("{}: registered but no marker file", hits[0].display())),
            0 => bail!("workspace {n:?} not registered; see `code-sync workspace list`"),
            _ => bail!("workspace name {n:?} is ambiguous; give the path"),
        };
    }
    Ok(find_workspace(cwd).or_else(|| workspace_around(global, cwd)))
}

/// Lexical `.`/`..` folding on an absolute path (the target of a move may not exist yet,
/// so `canonicalize` is not an option).
pub fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}
