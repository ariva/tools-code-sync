//! TUI state and reducer. No terminal code here so tests can drive it:
//! messages from the sync threads and key presses go in, state comes out.

use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use anyhow::Result;

use crate::config::{
    self, Auth, Format, Global, OnDirty, Order, Repo, State, SyncMode, Tui, Workspace,
};
use crate::git::{self, Status};
use crate::history::{self, Run};
use crate::sync::{self, SyncEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Dashboard,
    Detail,
    /// `I`: the current repo's GitHub owner (user / org) and the group following it.
    Owner,
    DirtyPrompt,
    Progress,
    History,
    Workspaces,
    Settings,
    Columns,
    Edit,
    Help,
}

/// Everything that reaches the UI thread from workers.
pub enum Msg {
    Sync(SyncEvent),
    /// A dirty repo with no `on_dirty`: the worker waits on `reply`.
    Dirty {
        path: String,
        name: String,
        reply: Sender<OnDirty>,
    },
    Status {
        path: String,
        status: Option<Status>,
    },
    Listed(Result<Vec<String>, String>),
    /// GitHub facts for the detail popup, fetched on a thread when it opens.
    Github {
        path: String,
        result: Box<Result<crate::github::RepoInfo, String>>,
    },
    /// The owner popup's GitHub facts (`I`), keyed by the owner URL.
    Owner {
        url: String,
        result: Box<Result<crate::github::OwnerInfo, String>>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Updated,
    Failed,
    Skipped,
}

impl Filter {
    /// Tab order in the progress popup (`left` / `right`).
    pub const ALL: [Filter; 4] = [
        Filter::All,
        Filter::Updated,
        Filter::Failed,
        Filter::Skipped,
    ];
}

#[derive(Debug, Clone)]
pub struct LogLine {
    /// Row in the default `list` order, 0 for a line that is not a repo (`sync` errors).
    pub no: usize,
    pub name: String,
    pub state: State,
    pub old: Option<String>,
    pub hash: Option<String>,
    pub msg: String,
}

impl LogLine {
    pub fn changed(&self) -> bool {
        self.hash.is_some() && self.old.is_some() && self.hash != self.old
    }
    pub fn passes(&self, f: Filter) -> bool {
        match f {
            Filter::All => true,
            Filter::Updated => self.changed(),
            Filter::Failed => matches!(self.state, State::Error | State::Diverged),
            Filter::Skipped => self.msg.starts_with("skipped"),
        }
    }
}

#[derive(Debug, Default)]
pub struct Progress {
    pub running: bool,
    pub total: usize,
    pub active: Vec<String>,
    pub lines: Vec<LogLine>,
    pub filter: Filter,
    pub summary: Option<Run>,
    pub changelog: bool,
    pub logs: HashMap<String, Vec<String>>,
    /// First visible row once the user scrolled (`pinned`); otherwise the tail is shown.
    pub scroll: usize,
    pub pinned: bool,
    /// Rows the popup body had room for at the last draw; the reducer needs it to page.
    /// ponytail: a `Cell` written by the drawing code, the one place the height is known.
    pub shown: std::cell::Cell<usize>,
}

/// One body row of the progress popup.
pub enum ProgressRow<'a> {
    Line(&'a LogLine),
    /// A changelog commit under its repo's line.
    Log(&'a str),
    /// A repo whose changelog is empty.
    NoCommits,
}

impl Progress {
    /// The body rows: finished repos that pass the filter, each followed by its changelog
    /// when that is on. Drawn by `progress::draw`, counted here for scrolling.
    pub fn rows(&self) -> Vec<ProgressRow<'_>> {
        // by `no.`, whatever order the workers finished in
        let mut lines: Vec<&LogLine> = self
            .lines
            .iter()
            .filter(|l| l.passes(self.filter))
            .collect();
        lines.sort_by_key(|l| l.no);
        let mut out = vec![];
        for l in lines {
            out.push(ProgressRow::Line(l));
            if self.changelog && l.changed() {
                match self.logs.get(&l.name) {
                    Some(log) if log.is_empty() => out.push(ProgressRow::NoCommits),
                    Some(log) => out.extend(log.iter().map(|c| ProgressRow::Log(c))),
                    None => {}
                }
            }
        }
        out
    }

    /// Scroll with a movement key: the first visible row, or follow the tail again once it
    /// is in view (`end`, or stepping past the last row).
    fn scroll_by(&mut self, k: Key) {
        let max_top = self.rows().len().saturating_sub(self.shown.get().max(1));
        let cur = if self.pinned {
            self.scroll.min(max_top)
        } else {
            max_top
        };
        self.scroll = step(cur, max_top + 1, k);
        self.pinned = self.scroll < max_top;
    }
}

pub const SETTINGS: [&str; 6] = [
    "sync_mode",
    "on_dirty",
    "concurrency",
    "auth",
    "format",
    "dry_run",
];

/// Every dashboard column, in the shared `config::COLUMNS` order (the `C` popup lists them so
/// when nothing is saved).
pub const COLUMNS: [&str; 16] = config::COLUMNS;
/// `?` popup text. Keep it in step with the README's dashboard table.
pub const HELP: &str = "\
dashboard
  up/down      move (pgup/pgdn page,      enter   detail popup (also i); I owner popup
               home/end first/last; same in every list and popup)
  space        toggle sync (saved)        e       edit popup
  a / n        all on / all off (rows)    /       filter by name, nickname, group, url, text
  :            jump to a row number (the no. column); enter stays there, esc goes back
  s / S        sync selected / sync all   f       fetch-only run
  P            push repos ahead           t       re-list GitHub groups (new repos unchecked)
  p            progress popup             H       history of runs
  w            workspaces                 o       settings
  C            columns and sort order     ? / h   this help
  q            quit (a running sync finishes its current repos)

detail (enter / i)
  up/down  scroll
owner (I)   the repo's GitHub user / org: account, repos, forks, archived, activity, the group here
  d  cycle on_dirty     u  cycle auth     m  toggle submodules     o  open folder     e  edit     esc  back

edit (e)
  up/down (pgup/pgdn, home/end) pick a field, enter to type, enter saves, esc cancels
  left/right, ctrl+left/right by word, home/end, delete, backspace
  empty clears group / nickname / branch / description; name stays
  path renames the folder on disk (like `move`); url must be host/owner/repo

columns (C)
  first row: left/right cycle the sort order (same as `list --order`)
  space toggles a column, u/d move it, r resets to the defaults

progress (p)
  left/right (or a u x k) pick the filter: all, updated, failed, skipped
  up/down, pgup/pgdn, home/end scroll; end follows the tail again
  c changelog  s sync again  p/esc back

workspaces (w)        enter switch   d set default
settings (o)          up/down pick   enter/right next   left previous
dirty prompt          f fetch only   s stash, pull, pop   k skip
";

/// Fields the `e` popup edits, top to bottom.
pub const EDIT_FIELDS: [&str; 7] = [
    "group",
    "name",
    "nickname",
    "branch",
    "path",
    "url",
    "description",
];
/// Shown until the user picks otherwise: everything but `config::OPT_IN`.
fn default_columns() -> Vec<&'static str> {
    COLUMNS
        .iter()
        .copied()
        .filter(|c| !config::OPT_IN.contains(c))
        .collect()
}

pub struct App {
    pub ws: Arc<Mutex<Workspace>>,
    pub global: Global,
    pub screens: Vec<Screen>,
    /// Visible repo paths after search, dashboard order.
    pub rows: Vec<String>,
    pub cursor: usize,
    pub search: String,
    pub searching: bool,
    /// `:` mode: the number typed so far and the cursor before `:` (`esc` goes back to it);
    /// the cursor follows the number while it is typed.
    pub jump: Option<(String, usize)>,
    pub git: HashMap<String, Option<Status>>,
    pub progress: Progress,
    pub pending_dirty: Option<(String, String, Sender<OnDirty>)>,
    pub history: Vec<Run>,
    pub ws_cursor: usize,
    /// First visible line of the help popup.
    pub help_scroll: u16,
    /// Lines the detail popup is scrolled down (`up` / `down`); 0 when it opens.
    pub detail_scroll: u16,
    pub settings_cursor: usize,
    /// Dashboard sort order (`[tui] order` in the workspace file).
    pub order: Order,
    /// Every column with its visibility, in display order (`[tui] columns`).
    pub columns: Vec<(&'static str, bool)>,
    /// Row in the `C` popup: 0 = order, then one per column.
    pub col_cursor: usize,
    /// Field under the cursor in the `e` popup; `edit_buf` holds the text while typing.
    pub edit_cursor: usize,
    pub edit_buf: Option<String>,
    /// Cursor in `edit_buf`, in chars.
    pub edit_pos: usize,
    pub dry_run: bool,
    pub status_msg: String,
    pub listing: bool,
    /// Clone facts of the repo in the detail popup, read once when it opens (`enter` / `i`).
    pub facts: Option<crate::info::Local>,
    /// GitHub facts for the popup's repo (its path), `Err` with the reason; `None` while loading
    /// or when the repo is not on GitHub.
    pub github: Option<(String, Result<crate::github::RepoInfo, String>)>,
    pub github_loading: bool,
    /// The owner popup (`I`): the owner URL it shows, its GitHub facts once they land.
    pub owner_url: String,
    pub owner: Option<Result<crate::github::OwnerInfo, String>>,
    pub owner_loading: bool,
    /// No GitHub requests from the popup (tests; `CODE_SYNC_OFFLINE=1`).
    pub offline: bool,
    pub quit: bool,
    pub tx: Sender<Msg>,
    pub rx: Receiver<Msg>,
}

impl App {
    pub fn new(ws: Workspace, global: Global) -> App {
        let (tx, rx) = mpsc::channel();
        let mut app = App {
            ws: Arc::new(Mutex::new(ws)),
            global,
            screens: vec![Screen::Dashboard],
            rows: vec![],
            cursor: 0,
            search: String::new(),
            searching: false,
            jump: None,
            git: HashMap::new(),
            progress: Progress::default(),
            pending_dirty: None,
            history: vec![],
            ws_cursor: 0,
            help_scroll: 0,
            detail_scroll: 0,
            settings_cursor: 0,
            order: Order::Group,
            columns: vec![],
            col_cursor: 0,
            edit_cursor: 0,
            edit_buf: None,
            edit_pos: 0,
            dry_run: false,
            status_msg: String::new(),
            listing: false,
            facts: None,
            github: None,
            github_loading: false,
            owner_url: String::new(),
            owner: None,
            owner_loading: false,
            offline: crate::github::offline(),
            quit: false,
            tx,
            rx,
        };
        app.reload();
        app
    }

    pub fn screen(&self) -> Screen {
        *self.screens.last().unwrap_or(&Screen::Dashboard)
    }
    fn push(&mut self, s: Screen) {
        self.screens.push(s);
    }
    /// `s` / `S` / `P` while a sync runs: back into the progress popup, with a note.
    fn show_running(&mut self) {
        self.status_msg = "a sync is already running (p opens this popup, esc hides it)".into();
        if self.screen() != Screen::Progress {
            self.push(Screen::Progress);
        }
    }
    fn pop(&mut self) {
        if self.screens.len() > 1 {
            self.screens.pop();
        }
    }

    /// Rebuild rows from the workspace and the search string, sorted like `list --order`.
    pub fn rebuild_rows(&mut self) {
        let ws = self.ws.lock().unwrap();
        let q = self.search.to_lowercase();
        let mut rows: Vec<&Repo> = ws
            .data
            .groups
            .iter()
            .flat_map(|g| g.repos.iter().map(move |r| (g, r)))
            .filter(|(g, r)| {
                q.is_empty()
                    || r.name.to_lowercase().contains(&q)
                    || r.nickname
                        .as_deref()
                        .is_some_and(|k| k.to_lowercase().contains(&q))
                    || r.group
                        .as_deref()
                        .is_some_and(|k| k.to_lowercase().contains(&q))
                    || g.url.to_lowercase().contains(&q)
                    || r.description.short.to_lowercase().contains(&q)
            })
            .map(|(_, r)| r)
            .collect();
        self.order.sort(&mut rows);
        self.rows = rows.iter().map(|r| r.path.clone()).collect();
        self.cursor = self.cursor.min(self.rows.len().saturating_sub(1));
    }

    /// Order and columns from the workspace file; saved names first, hidden ones after.
    fn load_prefs(&mut self) {
        let t = self.ws.lock().unwrap().data.tui.clone();
        self.order = t.order.unwrap_or_default();
        let shown: Vec<&str> = if t.columns.is_empty() {
            default_columns()
        } else {
            t.columns
                .iter()
                .map(|s| if s == "updated" { "synced" } else { s.as_str() }) // pre-shared-list name
                .collect()
        };
        self.columns = shown
            .iter()
            .filter_map(|s| COLUMNS.iter().find(|c| c == &s).map(|c| (*c, true)))
            .collect();
        // a column the file does not name (hidden, or newer than the file) sits where the
        // shared list puts it: after the nearest listed column before it, not at the end
        for (i, c) in COLUMNS.iter().enumerate() {
            if self.columns.iter().any(|(x, _)| x == c) {
                continue;
            }
            let at = COLUMNS[..i]
                .iter()
                .rev()
                .find_map(|p| self.columns.iter().position(|(x, _)| x == p))
                .map_or(0, |p| p + 1);
            self.columns.insert(at, (c, false));
        }
    }

    pub fn visible_columns(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.columns.iter().filter(|(_, on)| *on).map(|(c, _)| *c)
    }

    fn save_prefs(&mut self) {
        let mut ws = self.ws.lock().unwrap();
        ws.data.tui = Tui {
            order: Some(self.order),
            columns: self.visible_columns().map(String::from).collect(),
        };
        if let Err(e) = ws.save() {
            self.status_msg = format!("save failed: {e}");
        }
    }

    /// `C` popup: row 0 cycles the order, any other row toggles that column.
    fn edit_columns(&mut self, dir: i32) {
        if self.col_cursor == 0 {
            let i = Order::ALL
                .iter()
                .position(|o| *o == self.order)
                .unwrap_or(0) as i32;
            self.order = Order::ALL[(i + dir).rem_euclid(Order::ALL.len() as i32) as usize];
        } else if let Some(c) = self.columns.get_mut(self.col_cursor - 1) {
            if c.0 == "name" {
                self.status_msg = "name is always shown".into();
                return;
            }
            c.1 = !c.1;
        }
        self.save_prefs();
        self.rebuild_rows();
    }

    fn move_column(&mut self, dir: i32) {
        let Some(i) = self.col_cursor.checked_sub(1) else {
            return;
        };
        let j = i as i32 + dir;
        if j < 0 || j as usize >= self.columns.len() {
            return;
        }
        self.columns.swap(i, j as usize);
        self.col_cursor = j as usize + 1;
        self.save_prefs();
    }

    /// Rebuild rows but keep the cursor on `path` (the row may have moved after an edit).
    fn rebuild_rows_keep(&mut self, path: &str) {
        self.rebuild_rows();
        if let Some(i) = self.rows.iter().position(|p| p == path) {
            self.cursor = i;
        }
    }

    /// What the `e` popup shows for `field`, and what typing starts from.
    pub fn edit_value(r: &Repo, field: &str) -> String {
        match field {
            "group" => r.group.clone().unwrap_or_default(),
            "name" => r.name.clone(),
            "nickname" => r.nickname.clone().unwrap_or_default(),
            "branch" => r.default_branch.clone().unwrap_or_default(),
            "path" => r.path.clone(),
            "url" => r.url.clone(),
            _ => r.description.short.clone(),
        }
    }

    /// Enter in the `e` popup: apply the typed value to the field under the cursor and save.
    /// Same rules as `set` (empty clears group / nickname / branch, name stays non-empty);
    /// `path` goes through `move` (folder renamed when it is on disk), `url` must parse.
    fn commit_edit(&mut self, value: String) {
        let Some(path) = self.current_path().cloned() else {
            return;
        };
        let field = EDIT_FIELDS[self.edit_cursor];
        let v = value.trim().to_string();
        let opt = (!v.is_empty()).then_some(v.clone());
        match field {
            "name" if v.is_empty() => self.status_msg = "name cannot be empty".into(),
            "name" => self.edit_repo(|r| r.name = v),
            "group" => self.edit_repo(|r| r.group = opt),
            "nickname" => self.edit_repo(|r| r.nickname = opt),
            "branch" => self.edit_repo(|r| r.default_branch = opt),
            "description" => self.edit_repo(|r| {
                r.description_custom = !v.is_empty();
                r.description.short = v;
            }),
            "url" => match crate::github::parse_url(&v) {
                Ok(t) if t.repo.is_some() => self.edit_repo(|r| {
                    r.url = t.https_url();
                    r.ssh_url = t.ssh_url();
                }),
                _ => self.status_msg = format!("{v}: not a repo url (host/owner/repo)"),
            },
            _ => {
                if self.progress.running {
                    self.status_msg = "wait for the sync to finish".into();
                    return;
                }
                let mut ws = self.ws.lock().unwrap();
                let Some(r) = ws.repos().find(|r| r.path == path).cloned() else {
                    return;
                };
                let plan = sync::move_plan(&ws, None, &[&r], None, Some(&v));
                let msg = match plan.first().and_then(|p| p.skip.clone()) {
                    Some(why) => why,
                    None => match sync::move_repos(&mut ws, None, &plan) {
                        Ok(_) => format!("moved to {}", plan[0].to),
                        Err(e) => format!("move failed: {e}"),
                    },
                };
                let new = plan[0].to.clone();
                drop(ws);
                self.status_msg = msg;
                self.git.remove(&path);
                self.rebuild_rows_keep(&new);
                self.refresh_statuses();
                return;
            }
        }
        self.rebuild_rows_keep(&path);
    }

    /// Rows, history and git statuses after the workspace changed.
    pub fn reload(&mut self) {
        self.load_prefs();
        self.rebuild_rows();
        self.history = history::read(&self.ws.lock().unwrap().history_file());
        self.refresh_statuses();
    }

    /// `git status` for every repo on a background thread.
    pub fn refresh_statuses(&mut self) {
        let ws = self.ws.lock().unwrap();
        let items: Vec<(String, std::path::PathBuf)> = ws
            .repos()
            .map(|r| (r.path.clone(), ws.repo_dir(r)))
            .collect();
        drop(ws);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            for (path, dir) in items {
                let status = if git::is_repo(&dir) {
                    git::status(&dir).ok()
                } else {
                    None
                };
                let _ = tx.send(Msg::Status { path, status });
            }
        });
    }

    pub fn current_path(&self) -> Option<&String> {
        self.rows.get(self.cursor)
    }
    pub fn current_repo(&self) -> Option<Repo> {
        let p = self.current_path()?;
        self.ws
            .lock()
            .unwrap()
            .repos()
            .find(|r| &r.path == p)
            .cloned()
    }

    /// `enter` / `i`: the detail popup, with the clone's facts read once (git log, branches,
    /// submodules), never per frame.
    fn open_detail(&mut self) {
        let Some(r) = self.current_repo() else { return };
        let (dir, act) = {
            let ws = self.ws.lock().unwrap();
            (
                ws.repo_dir(&r),
                r.activity.unwrap_or(ws.opts(&self.global).activity()),
            )
        };
        self.facts = crate::git::is_repo(&dir).then(|| crate::info::local(&dir, act));
        self.github = None;
        self.github_loading = false;
        self.detail_scroll = 0;
        // GitHub on a thread: the popup opens at once and the counts land when they come
        if let Some(t) = crate::github::parse_url(&r.url)
            .ok()
            .filter(|t| !self.offline && t.host.starts_with("github.com") && t.repo.is_some())
        {
            self.github_loading = true;
            let tx = self.tx.clone();
            let path = r.path.clone();
            std::thread::spawn(move || {
                let token = crate::github::token();
                let name = t.repo.clone().unwrap_or_default();
                let result = crate::github::repo(&t.owner, &name, token.as_deref())
                    .map(|mut g| {
                        crate::github::repo_counts(
                            &mut g,
                            &t.owner,
                            act.active_days,
                            token.as_deref(),
                        );
                        g
                    })
                    .map_err(|e| e.to_string());
                let _ = tx.send(Msg::Github {
                    path,
                    result: Box::new(result),
                });
            });
        }
        self.push(Screen::Detail);
    }

    /// `I`: the current repo's owner. The workspace side shows at once, GitHub on a thread.
    fn open_owner(&mut self) {
        let Some(r) = self.current_repo() else { return };
        let Ok(t) = crate::github::parse_url(&r.url) else {
            self.status_msg = "not a GitHub repo".into();
            return;
        };
        let t = crate::github::Target {
            host: t.host,
            owner: t.owner,
            repo: None,
        };
        self.owner_url = t.https_url();
        self.owner = None;
        self.owner_loading = false;
        self.detail_scroll = 0;
        if !self.offline && t.github_api() {
            self.owner_loading = true;
            let tx = self.tx.clone();
            let url = self.owner_url.clone();
            std::thread::spawn(move || {
                let token = crate::github::token();
                let result =
                    crate::github::owner(&t.owner, token.as_deref()).map_err(|e| e.to_string());
                let _ = tx.send(Msg::Owner {
                    url,
                    result: Box::new(result),
                });
            });
        }
        self.push(Screen::Owner);
    }

    fn edit_repo(&mut self, f: impl FnOnce(&mut Repo)) {
        let Some(p) = self.current_path().cloned() else {
            return;
        };
        let mut ws = self.ws.lock().unwrap();
        if let Some(r) = ws.find_repo_mut(&p) {
            f(r);
        }
        if let Err(e) = ws.save() {
            self.status_msg = format!("save failed: {e}");
        }
    }

    fn set_all(&mut self, on: bool) {
        let rows = self.rows.clone();
        let mut ws = self.ws.lock().unwrap();
        for r in ws.repos_mut() {
            if rows.contains(&r.path) {
                r.sync = on;
            }
        }
        let _ = ws.save();
    }

    // ---- sync -----------------------------------------------------------------

    pub fn start_sync(&mut self, all: bool, mode: Option<SyncMode>) {
        if self.progress.running {
            self.show_running();
            return;
        }
        let ws = self.ws.lock().unwrap();
        let opts = ws.opts(&self.global);
        let mode = mode.unwrap_or(opts.sync_mode());
        let selected: Vec<Repo> = sync::select(&ws, &[], all).into_iter().cloned().collect();
        let snapshot = ws.clone();
        drop(ws);
        if selected.is_empty() {
            self.status_msg = "nothing selected: toggle repos with space".into();
            return;
        }
        self.progress = Progress {
            running: true,
            total: selected.len(),
            ..Progress::default()
        };
        self.push(Screen::Progress);
        let ro = sync::RunOpts::from_opts(&opts, mode);
        let ws = Arc::clone(&self.ws);
        let tx = self.tx.clone();
        let dry = self.dry_run;
        std::thread::spawn(move || {
            let refs: Vec<&Repo> = selected.iter().collect();
            let plan = sync::plan(&snapshot, &refs, mode);
            if dry {
                for p in &plan {
                    let _ = tx.send(Msg::Sync(SyncEvent::Done {
                        name: p.name.clone(),
                        state: State::New,
                        old_hash: None,
                        hash: None,
                        msg: format!("dry run: {} ({})", p.action.name(), p.reason),
                    }));
                }
                let _ = tx.send(Msg::Sync(SyncEvent::Finished(Run {
                    total: plan.len(),
                    ..Run::default()
                })));
                return;
            }
            let ask_tx = tx.clone();
            let paths: HashMap<String, String> = plan
                .iter()
                .map(|p| (p.name.clone(), p.path.clone()))
                .collect();
            let ask = move |name: &str| -> OnDirty {
                let (rtx, rrx) = mpsc::channel();
                let _ = ask_tx.send(Msg::Dirty {
                    path: paths.get(name).cloned().unwrap_or_default(),
                    name: name.into(),
                    reply: rtx,
                });
                rrx.recv().unwrap_or(OnDirty::Fetch)
            };
            let (stx, srx) = mpsc::channel();
            let fwd = tx.clone();
            let forwarder = std::thread::spawn(move || {
                for ev in srx {
                    let _ = fwd.send(Msg::Sync(ev));
                }
            });
            if let Err(e) = sync::run(&ws, plan, &ro, &stx, &ask) {
                let _ = tx.send(Msg::Sync(SyncEvent::Done {
                    name: "sync".into(),
                    state: State::Error,
                    old_hash: None,
                    hash: None,
                    msg: e.to_string(),
                }));
                let _ = tx.send(Msg::Sync(SyncEvent::Finished(Run::default())));
            }
            drop(stx);
            let _ = forwarder.join();
        });
    }

    /// Push selected repos that are ahead of upstream (`P`); plain push, never force.
    pub fn start_push(&mut self) {
        if self.progress.running {
            self.show_running();
            return;
        }
        let ws = self.ws.lock().unwrap();
        let selected: Vec<Repo> = sync::select(&ws, &[], false).into_iter().cloned().collect();
        let snapshot = ws.clone();
        drop(ws);
        if selected.is_empty() {
            self.status_msg = "nothing selected: toggle repos with space".into();
            return;
        }
        self.progress = Progress {
            running: true,
            total: selected.len(),
            ..Progress::default()
        };
        self.push(Screen::Progress);
        let tx = self.tx.clone();
        let dry = self.dry_run;
        std::thread::spawn(move || {
            let refs: Vec<&Repo> = selected.iter().collect();
            let plan = sync::push_plan(&snapshot, &refs, true);
            if dry {
                for p in &plan {
                    let _ = tx.send(Msg::Sync(SyncEvent::Done {
                        name: p.name.clone(),
                        state: State::New,
                        old_hash: None,
                        hash: None,
                        msg: match &p.skip {
                            Some(why) => format!("dry run: skip ({why})"),
                            None => format!("dry run: push +{}", p.ahead),
                        },
                    }));
                }
                let _ = tx.send(Msg::Sync(SyncEvent::Finished(Run {
                    total: plan.len(),
                    ..Run::default()
                })));
                return;
            }
            let (stx, srx) = mpsc::channel();
            let fwd = tx.clone();
            let forwarder = std::thread::spawn(move || {
                for ev in srx {
                    let _ = fwd.send(Msg::Sync(ev));
                }
            });
            sync::push(&snapshot, &plan, &stx);
            drop(stx);
            let _ = forwarder.join();
        });
    }

    /// Re-list every GitHub group on a background thread (`t`).
    pub fn start_listing(&mut self) {
        if self.listing {
            return;
        }
        self.listing = true;
        let ws = Arc::clone(&self.ws);
        let opts = ws.lock().unwrap().opts(&self.global);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = (|| -> Result<Vec<String>> {
                let groups = ws.lock().unwrap().data.groups.clone();
                let token = crate::github::token();
                let mut new = vec![];
                for mut g in groups.into_iter().filter(|g| g.kind.is_listed()) {
                    let t = crate::github::parse_url(&g.url)?;
                    let filters = g.filters.unwrap_or(opts.filters());
                    let repos = match g.kind {
                        config::Kind::GithubMine => crate::github::list_mine(
                            token
                                .as_deref()
                                .ok_or_else(|| anyhow::anyhow!(crate::github::TOKEN_HINT))?,
                            filters,
                        )?,
                        _ => crate::github::list_owner(&t.owner, token.as_deref(), filters)?.0,
                    };
                    new.extend(crate::github::merge_listing(
                        &mut g,
                        &repos,
                        opts.structure(),
                        false,
                    ));
                    let mut w = ws.lock().unwrap();
                    if let Some(slot) = w.data.groups.iter_mut().find(|x| x.url == g.url) {
                        *slot = g;
                    }
                    w.save()?;
                }
                Ok(new)
            })();
            let _ = tx.send(Msg::Listed(r.map_err(|e| e.to_string())));
        });
    }

    // ---- reducer: messages ----------------------------------------------------

    pub fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Sync(SyncEvent::Started(name)) => self.progress.active.push(name),
            Msg::Sync(SyncEvent::Done {
                name,
                state,
                old_hash,
                hash,
                msg,
            }) => {
                self.progress.active.retain(|n| n != &name);
                let no = {
                    let ws = self.ws.lock().unwrap();
                    ws.find_repo(&name).map_or(0, |r| ws.list_no(&r.path))
                };
                self.progress.lines.push(LogLine {
                    no,
                    name,
                    state,
                    old: old_hash,
                    hash,
                    msg,
                });
            }
            Msg::Sync(SyncEvent::Finished(run)) => {
                self.progress.running = false;
                self.progress.active.clear();
                self.progress.summary = Some(run);
                self.history = history::read(&self.ws.lock().unwrap().history_file());
                self.refresh_statuses();
            }
            Msg::Dirty { path, name, reply } => {
                self.pending_dirty = Some((path, name, reply));
                if self.screen() != Screen::DirtyPrompt {
                    self.push(Screen::DirtyPrompt);
                }
            }
            Msg::Status { path, status } => {
                self.git.insert(path, status);
            }
            Msg::Github { path, result } => {
                if self.current_path() == Some(&path) {
                    self.github_loading = false;
                    self.github = Some((path, *result));
                }
            }
            Msg::Owner { url, result } => {
                if self.owner_url == url {
                    self.owner_loading = false;
                    self.owner = Some(*result);
                }
            }
            Msg::Listed(r) => {
                self.listing = false;
                match r {
                    Ok(new) if new.is_empty() => {
                        self.status_msg = "listing refreshed: no new repos".into()
                    }
                    Ok(new) => {
                        // name with the day of its last push, so the message says what is alive
                        let ws = self.ws.lock().unwrap();
                        let named: Vec<String> = new
                            .iter()
                            .map(|n| match ws.repos().find(|r| &r.name == n) {
                                Some(r) => format!(
                                    "{n} ({})",
                                    r.pushed_at
                                        .as_deref()
                                        .map(|d| &d[..d.len().min(10)])
                                        .unwrap_or("-")
                                ),
                                None => n.clone(),
                            })
                            .collect();
                        drop(ws);
                        self.status_msg =
                            format!("{} new repos (unchecked): {}", new.len(), named.join(", "))
                    }
                    Err(e) => self.status_msg = format!("listing failed: {e}"),
                }
                self.rebuild_rows();
            }
        }
    }

    pub fn answer_dirty(&mut self, d: OnDirty) {
        if let Some((_, _, reply)) = self.pending_dirty.take() {
            let _ = reply.send(d);
        }
        if self.screen() == Screen::DirtyPrompt {
            self.pop();
        }
    }

    // ---- reducer: keys --------------------------------------------------------

    /// One key press. `ch` is the printable char, `code` the named key.
    pub fn key(&mut self, k: Key) {
        self.status_msg.clear();
        if let Some(buf) = &mut self.edit_buf {
            let mut chars: Vec<char> = buf.chars().collect();
            let pos = &mut self.edit_pos;
            *pos = (*pos).min(chars.len());
            let word = |c: char| c.is_alphanumeric();
            match k {
                Key::Char(c) => {
                    chars.insert(*pos, c);
                    *pos += 1;
                }
                Key::Backspace if *pos > 0 => {
                    *pos -= 1;
                    chars.remove(*pos);
                }
                Key::Delete if *pos < chars.len() => {
                    chars.remove(*pos);
                }
                Key::Left => *pos = pos.saturating_sub(1),
                Key::Right => *pos = (*pos + 1).min(chars.len()),
                Key::Home => *pos = 0,
                Key::End => *pos = chars.len(),
                // ctrl+left / ctrl+right: over separators, then over the word
                Key::WordLeft => {
                    while *pos > 0 && !word(chars[*pos - 1]) {
                        *pos -= 1;
                    }
                    while *pos > 0 && word(chars[*pos - 1]) {
                        *pos -= 1;
                    }
                }
                Key::WordRight => {
                    while *pos < chars.len() && word(chars[*pos]) {
                        *pos += 1;
                    }
                    while *pos < chars.len() && !word(chars[*pos]) {
                        *pos += 1;
                    }
                }
                Key::Esc => {
                    self.edit_buf = None;
                    return;
                }
                Key::Enter => {
                    let v = self.edit_buf.take().unwrap_or_default();
                    self.commit_edit(v);
                    return;
                }
                _ => {}
            }
            *buf = chars.into_iter().collect();
            return;
        }
        if self.searching {
            match k {
                Key::Esc => {
                    self.search.clear();
                    self.searching = false;
                }
                Key::Enter => self.searching = false,
                Key::Backspace => {
                    self.search.pop();
                }
                Key::Char(c) => self.search.push(c),
                _ => {}
            }
            self.rebuild_rows();
            return;
        }
        if let Some((n, from)) = &mut self.jump {
            match k {
                Key::Enter => self.jump = None,
                Key::Esc => {
                    self.cursor = *from;
                    self.jump = None;
                }
                Key::Backspace => {
                    n.pop();
                }
                Key::Char(c) if c.is_ascii_digit() => n.push(c),
                _ => {}
            }
            // the row with that `no.` among the visible ones; a number no row has leaves the cursor
            if let Some(no) = self
                .jump
                .as_ref()
                .and_then(|(n, _)| n.parse::<usize>().ok())
            {
                let ws = self.ws.lock().unwrap();
                let at = self.rows.iter().position(|p| ws.list_no(p) == no);
                drop(ws);
                if let Some(i) = at {
                    self.cursor = i;
                }
            }
            return;
        }
        if k == Key::Char('q') && self.screen() != Screen::DirtyPrompt {
            self.quit = true;
            return;
        }
        match self.screen() {
            Screen::Dashboard => self.key_dashboard(k),
            Screen::Owner => match k {
                Key::Esc | Key::Enter => self.pop(),
                k if k.moves() => {
                    self.detail_scroll = step(self.detail_scroll as usize, 61, k) as u16
                }
                _ => {}
            },
            Screen::Detail => match k {
                Key::Esc | Key::Enter => self.pop(),
                // ponytail: capped at the rows `info` has (about 50), not the wrapped height;
                // measure the paragraph if a long description needs more
                k if k.moves() => {
                    self.detail_scroll = step(self.detail_scroll as usize, 61, k) as u16
                }
                Key::Char('d') => self.edit_repo(|r| {
                    r.on_dirty = Some(match r.on_dirty {
                        None | Some(OnDirty::Skip) => OnDirty::Fetch,
                        Some(OnDirty::Fetch) => OnDirty::Stash,
                        Some(OnDirty::Stash) => OnDirty::Skip,
                    })
                }),
                Key::Char('u') => self.edit_repo(|r| {
                    r.auth = Some(if r.auth == Some(Auth::Ssh) {
                        Auth::Https
                    } else {
                        Auth::Ssh
                    })
                }),
                Key::Char('m') => self.edit_repo(|r| r.submodules = !r.submodules),
                Key::Char('o') => {
                    if let Some(r) = self.current_repo() {
                        let dir = self.ws.lock().unwrap().repo_dir(&r);
                        open_path(&dir);
                    }
                }
                Key::Char('e') => {
                    self.edit_cursor = 0;
                    self.push(Screen::Edit)
                }
                _ => {}
            },
            Screen::Edit => match k {
                Key::Esc => self.pop(),
                k if k.moves() => self.edit_cursor = step(self.edit_cursor, EDIT_FIELDS.len(), k),
                Key::Enter => {
                    if let Some(r) = self.current_repo() {
                        let v = Self::edit_value(&r, EDIT_FIELDS[self.edit_cursor]);
                        self.edit_pos = v.chars().count();
                        self.edit_buf = Some(v);
                    }
                }
                _ => {}
            },
            Screen::DirtyPrompt => match k {
                Key::Char('f') | Key::Enter => self.answer_dirty(OnDirty::Fetch),
                Key::Char('s') => self.answer_dirty(OnDirty::Stash),
                Key::Char('k') | Key::Esc => self.answer_dirty(OnDirty::Skip),
                _ => {}
            },
            Screen::Progress => match k {
                Key::Esc | Key::Char('p') => {
                    if self.progress.changelog {
                        self.progress.changelog = false;
                    } else {
                        self.pop();
                    }
                }
                Key::Char('a') => self.progress.filter = Filter::All,
                Key::Char('u') => self.progress.filter = Filter::Updated,
                Key::Char('x') => self.progress.filter = Filter::Failed,
                Key::Char('k') => self.progress.filter = Filter::Skipped,
                Key::Left | Key::Right => {
                    let i = Filter::ALL
                        .iter()
                        .position(|f| *f == self.progress.filter)
                        .unwrap_or(0) as i32;
                    let d = if k == Key::Right { 1 } else { -1 };
                    self.progress.filter = Filter::ALL[(i + d).rem_euclid(4) as usize];
                }
                k if k.moves() => self.progress.scroll_by(k),
                Key::Char('c') => {
                    self.progress.changelog = !self.progress.changelog;
                    if self.progress.changelog {
                        self.load_changelog();
                    }
                }
                Key::Char('s') => self.start_sync(false, None),
                _ => {}
            },
            Screen::History | Screen::Workspaces | Screen::Settings | Screen::Columns => {
                self.key_list(k)
            }
            Screen::Help => match k {
                Key::Esc | Key::Char('?') | Key::Char('h') => self.pop(),
                k if k.moves() => {
                    self.help_scroll =
                        step(self.help_scroll as usize, HELP.lines().count(), k) as u16
                }
                _ => {}
            },
        }
    }

    fn key_dashboard(&mut self, k: Key) {
        match k {
            k if k.moves() => self.cursor = step(self.cursor, self.rows.len(), k),
            Key::Char(' ') => self.edit_repo(|r| r.sync = !r.sync),
            Key::Char('a') => self.set_all(true),
            Key::Char('n') => self.set_all(false),
            Key::Char('/') => self.searching = true,
            Key::Char(':') => self.jump = Some((String::new(), self.cursor)),
            Key::Enter | Key::Char('i') => self.open_detail(),
            Key::Char('I') => self.open_owner(),
            Key::Char('s') => self.start_sync(false, None),
            Key::Char('S') => self.start_sync(true, None),
            Key::Char('f') => self.start_sync(false, Some(SyncMode::Fetch)),
            Key::Char('P') => self.start_push(),
            Key::Char('t') => self.start_listing(),
            Key::Char('p') => {
                if !self.progress.lines.is_empty() || self.progress.running {
                    self.push(Screen::Progress)
                }
            }
            Key::Char('H') => self.push(Screen::History),
            Key::Char('?') | Key::Char('h') => {
                self.help_scroll = 0;
                self.push(Screen::Help)
            }
            Key::Char('w') => self.push(Screen::Workspaces),
            Key::Char('o') => self.push(Screen::Settings),
            Key::Char('C') => {
                self.col_cursor = 0;
                self.push(Screen::Columns)
            }
            Key::Char('e') => {
                if self.current_path().is_some() {
                    self.edit_cursor = 0;
                    self.push(Screen::Edit)
                }
            }
            Key::Esc => {
                self.search.clear();
                self.rebuild_rows();
            }
            _ => {}
        }
    }

    fn key_list(&mut self, k: Key) {
        let screen = self.screen();
        match (screen, k) {
            (_, Key::Esc) => self.pop(),
            (Screen::Workspaces, k) if k.moves() => {
                self.ws_cursor = step(self.ws_cursor, self.global.workspaces.len(), k)
            }
            (Screen::Workspaces, Key::Enter) => self.switch_workspace(),
            (Screen::Workspaces, Key::Char('d')) => {
                if let Some(p) = self.global.workspaces.get(self.ws_cursor).cloned() {
                    self.global.default_workspace = Some(p);
                    self.status_msg = match config::save_global(&self.global) {
                        Ok(()) => "default workspace saved".into(),
                        Err(e) => format!("save failed: {e}"),
                    };
                }
            }
            (Screen::Settings, k) if k.moves() => {
                self.settings_cursor = step(self.settings_cursor, SETTINGS.len(), k)
            }
            (Screen::Settings, Key::Enter | Key::Right | Key::Char(' ')) => self.cycle_setting(1),
            (Screen::Settings, Key::Left) => self.cycle_setting(-1),
            // row 0 is the sort order, then one row per column
            (Screen::Columns, k) if k.moves() => {
                self.col_cursor = step(self.col_cursor, self.columns.len() + 1, k)
            }
            (Screen::Columns, Key::Enter | Key::Right | Key::Char(' ')) => self.edit_columns(1),
            (Screen::Columns, Key::Left) => self.edit_columns(-1),
            (Screen::Columns, Key::Char('u')) => self.move_column(-1),
            (Screen::Columns, Key::Char('d')) => self.move_column(1),
            (Screen::Columns, Key::Char('r')) => {
                // defaults are not written: the `[tui]` table goes away
                let mut ws = self.ws.lock().unwrap();
                ws.data.tui = Tui::default();
                if let Err(e) = ws.save() {
                    self.status_msg = format!("save failed: {e}");
                }
                drop(ws);
                self.load_prefs();
                self.rebuild_rows();
            }
            _ => {}
        }
    }

    fn switch_workspace(&mut self) {
        if self.progress.running {
            self.status_msg = "wait for the sync to finish".into();
            return;
        }
        let Some(dir) = self.global.workspaces.get(self.ws_cursor).cloned() else {
            return;
        };
        match config::registry_file(&dir).map(|f| Workspace::load(&f)) {
            Some(Ok(ws)) => {
                *self.ws.lock().unwrap() = ws;
                self.git.clear();
                self.progress = Progress::default();
                self.cursor = 0;
                self.reload();
                self.screens = vec![Screen::Dashboard];
            }
            Some(Err(e)) => self.status_msg = format!("{e}"),
            None => self.status_msg = format!("{}: no code-sync.toml or .json", dir.display()),
        }
    }

    /// Current value of each setting, as shown.
    pub fn setting_value(&self, i: usize) -> String {
        let ws = self.ws.lock().unwrap();
        let o = ws.opts(&self.global);
        match SETTINGS[i] {
            "sync_mode" => format!("{:?}", o.sync_mode()).to_lowercase(),
            "on_dirty" => o.on_dirty().name().into(),
            "concurrency" => o.concurrency().to_string(),
            "auth" => format!("{:?}", o.auth()).to_lowercase(),
            "format" => ws.format().ext().into(),
            _ => {
                if self.dry_run {
                    "on".into()
                } else {
                    "off".into()
                }
            }
        }
    }

    fn cycle_setting(&mut self, dir: i32) {
        if self.progress.running {
            self.status_msg = "wait for the sync to finish".into();
            return;
        }
        let mut ws = self.ws.lock().unwrap();
        let o = ws.opts(&self.global);
        match SETTINGS[self.settings_cursor] {
            "sync_mode" => {
                ws.data.opts.sync_mode = Some(if o.sync_mode() == SyncMode::Pull {
                    SyncMode::Fetch
                } else {
                    SyncMode::Pull
                })
            }
            "on_dirty" => {
                let i = OnDirty::ALL
                    .iter()
                    .position(|x| *x == o.on_dirty())
                    .unwrap_or(0) as i32;
                ws.data.opts.on_dirty = Some(OnDirty::ALL[(i + dir).rem_euclid(3) as usize]);
            }
            "concurrency" => {
                ws.data.opts.concurrency =
                    Some((o.concurrency() as i32 + dir).clamp(1, 32) as usize)
            }
            "auth" => {
                ws.data.opts.auth = Some(if o.auth() == Auth::Https {
                    Auth::Ssh
                } else {
                    Auth::Https
                })
            }
            "format" => {
                let new = if ws.format() == Format::Json {
                    Format::Toml
                } else {
                    Format::Json
                };
                let old = ws.file.clone();
                ws.file = old.with_extension(new.ext());
                match ws.save() {
                    Ok(()) => {
                        let _ = std::fs::remove_file(&old);
                        // keep the registry pointing at the renamed file
                        let (o, n) = (
                            old.canonicalize().unwrap_or(old.clone()),
                            ws.file.canonicalize().unwrap_or(ws.file.clone()),
                        );
                        for w in self
                            .global
                            .workspaces
                            .iter_mut()
                            .chain(self.global.default_workspace.iter_mut())
                        {
                            if *w == o {
                                *w = n.clone();
                            }
                        }
                        if self.global.workspaces.contains(&n) {
                            let _ = config::save_global(&self.global);
                        }
                    }
                    Err(e) => {
                        ws.file = old;
                        self.status_msg = format!("format switch failed: {e}");
                    }
                }
                return;
            }
            _ => {
                drop(ws);
                self.dry_run = !self.dry_run;
                return;
            }
        }
        if let Err(e) = ws.save() {
            self.status_msg = format!("save failed: {e}");
        }
    }

    fn load_changelog(&mut self) {
        let ws = self.ws.lock().unwrap();
        for l in &self.progress.lines {
            if l.changed()
                && !self.progress.logs.contains_key(&l.name)
                && let Some(r) = ws.repos().find(|r| r.name == l.name)
            {
                let log = git::log_range(
                    &ws.repo_dir(r),
                    l.old.as_deref().unwrap(),
                    l.hash.as_deref().unwrap(),
                );
                self.progress.logs.insert(l.name.clone(), log);
            }
        }
    }

    pub fn footer(&self) -> &'static str {
        match self.screen() {
            Screen::Dashboard if self.searching => "type to filter   enter keep   esc clear",
            Screen::Dashboard if self.jump.is_some() => "type a row number   enter go   esc back",
            Screen::Dashboard => {
                "space toggle  a all  n none  / search  enter/i detail  s sync  S sync all  f fetch-only  P push  t relist  p progress  H history  w workspaces  o settings  C columns  e edit  ? help  q quit"
            }
            Screen::Detail => {
                "up/down scroll  d on_dirty  u auth  m submodules  o open folder  e edit  esc back"
            }
            Screen::Owner => "up/down scroll  esc back",
            Screen::Edit if self.edit_buf.is_some() => {
                "type  left/right  ctrl+left/right word  home/end  enter save  esc cancel"
            }
            Screen::Edit => "up/down pick  enter edit  esc back",
            Screen::DirtyPrompt => "f fetch only (default)   s stash, pull, pop   k skip",
            Screen::Progress => {
                "left/right filter (a u x k)  up/down scroll  c changelog  s sync again  p/esc back  q quit"
            }
            Screen::History => "esc back  q quit",
            Screen::Help => "up/down scroll  esc/? back  q quit",
            Screen::Workspaces => "enter switch  d set default  esc back",
            Screen::Settings => "up/down pick  enter/right next  left previous  esc back",
            Screen::Columns => {
                "up/down pick  space toggle  left/right order  u/d move column  r reset  esc back"
            }
        }
    }
}

/// Terminal-independent key, so tests need no crossterm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Up,
    Down,
    Left,
    Right,
    Enter,
    Esc,
    Backspace,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    /// ctrl+left / ctrl+right
    WordLeft,
    WordRight,
    Other,
}

impl Key {
    /// A key `step` moves a cursor with.
    pub fn moves(self) -> bool {
        matches!(
            self,
            Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End
        )
    }
}

/// Rows a page key jumps. ponytail: fixed, the reducer does not know the terminal height.
const PAGE: usize = 10;

/// `cur` after a movement key over `len` items (`cur` itself for any other key, or no items).
pub fn step(cur: usize, len: usize, k: Key) -> usize {
    let last = len.saturating_sub(1);
    match k {
        Key::Up => cur.saturating_sub(1),
        Key::Down => cur + 1,
        Key::PageUp => cur.saturating_sub(PAGE),
        Key::PageDown => cur + PAGE,
        Key::Home => 0,
        Key::End => last,
        _ => cur,
    }
    .min(last)
}

fn open_path(dir: &Path) {
    let cmd = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(cmd)
        .arg(dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}
