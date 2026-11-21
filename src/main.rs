// `code-sync` / `csync`: CLI entry. Resolves the workspace, dispatches commands.

use anyhow::{Context, Result, bail};
use clap::{Args, CommandFactory, Parser, Subcommand};
use code_sync::config::{
    self, Auth, Format, Global, Kind, OnDirty, Order, Repo, State, SyncMode, Workspace,
};
use code_sync::github::Target;
use code_sync::{git, github, history, info, sync, tui};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

// ---- output layer ---------------------------------------------------------------------------
// Text goes through `say!` (silent under --json); a command's JSON data is collected with
// `jset` / `jpush` / `jdata` and printed once, inside the envelope, when main returns.
static JSON: AtomicBool = AtomicBool::new(false);
static DATA: Mutex<Option<serde_json::Value>> = Mutex::new(None);
static WS_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);
/// Held while an inquire prompt owns the terminal (raw mode): the sync printer takes it per
/// line, so no result line lands mid-prompt and staircases; two dirty questions queue up.
static PROMPT: Mutex<()> = Mutex::new(());

macro_rules! say {
    ($($t:tt)*) => {
        if !JSON.load(Ordering::Relaxed) {
            println!($($t)*)
        }
    };
}

fn json_mode() -> bool {
    JSON.load(Ordering::Relaxed)
}

/// `data[key] = value` (data becomes an object if it is not one yet).
fn jset(key: &str, value: impl serde::Serialize) {
    let mut d = DATA.lock().unwrap();
    if !matches!(*d, Some(serde_json::Value::Object(_))) {
        *d = Some(serde_json::json!({}));
    }
    d.as_mut().unwrap()[key] = serde_json::to_value(value).unwrap_or(serde_json::Value::Null);
}

/// Append to the array at `data[key]`.
fn jpush(key: &str, value: impl serde::Serialize) {
    let mut d = DATA.lock().unwrap();
    if !matches!(*d, Some(serde_json::Value::Object(_))) {
        *d = Some(serde_json::json!({}));
    }
    let obj = d.as_mut().unwrap();
    if !obj[key].is_array() {
        obj[key] = serde_json::json!([]);
    }
    obj[key]
        .as_array_mut()
        .unwrap()
        .push(serde_json::to_value(value).unwrap_or(serde_json::Value::Null));
}

/// Replace the whole `data` (for commands whose output is one list or object).
fn jdata(value: impl serde::Serialize) {
    *DATA.lock().unwrap() = Some(serde_json::to_value(value).unwrap_or(serde_json::Value::Null));
}

/// The command path (`workspace.list`, `list` for a bare `code-sync --json`) and every
/// option that came from the command line, by id: `true` for a flag, a number when it reads
/// as one, else the text, a list when the option takes several. `--json` and help are left
/// out. Same shape as psm's envelope.
fn given(
    cmd: &clap::Command,
    matches: &clap::ArgMatches,
) -> (String, serde_json::Map<String, serde_json::Value>) {
    use clap::ArgAction;
    use clap::parser::ValueSource;
    use serde_json::Value;
    let scalar = |raw: &std::ffi::OsStr| -> Value {
        let text = raw.to_string_lossy();
        match text.as_ref() {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            t => t
                .parse::<i64>()
                .map_or_else(|_| Value::String(t.to_string()), Value::from),
        }
    };
    let mut path = Vec::new();
    let mut options = serde_json::Map::new();
    let (mut cmd, mut m) = (cmd, matches);
    loop {
        for arg in cmd.get_arguments() {
            let id = arg.get_id().as_str();
            if ["json", "help"].contains(&id)
                || options.contains_key(id)
                || m.value_source(id) != Some(ValueSource::CommandLine)
            {
                continue;
            }
            let value = match arg.get_action() {
                ArgAction::SetTrue | ArgAction::SetFalse => Value::Bool(m.get_flag(id)),
                ArgAction::Count => Value::from(m.get_count(id)),
                ArgAction::Help
                | ArgAction::HelpShort
                | ArgAction::HelpLong
                | ArgAction::Version => continue,
                _ => {
                    let mut values: Vec<Value> =
                        m.get_raw(id).into_iter().flatten().map(scalar).collect();
                    if values.len() == 1 && arg.get_num_args().is_none_or(|n| n.max_values() <= 1) {
                        values.pop().unwrap()
                    } else {
                        Value::Array(values)
                    }
                }
            };
            options.insert(id.to_string(), value);
        }
        match m.subcommand() {
            Some((name, sub)) => {
                path.push(name.to_string());
                cmd = cmd
                    .find_subcommand(name)
                    .expect("a matched subcommand exists");
                m = sub;
            }
            None => break,
        }
    }
    if path.is_empty() || path[0] == "tui" || path[0] == "select" {
        path = vec!["list".into()]; // no terminal UI in JSON mode
    }
    if path == ["workspace"] {
        path.push("list".into()); // bare `workspace` / `-w` lists
    }
    (path.join("."), options)
}

/// The one JSON document: who wrote it, what ran, when, how long, then `data`.
fn envelope(
    command: &str,
    options: serde_json::Map<String, serde_json::Value>,
    started: &str,
    begun: std::time::Instant,
    error: Option<String>,
) -> serde_json::Value {
    let mut doc = serde_json::json!({
        "code-sync": {
            "version": env!("CARGO_PKG_VERSION"),
            "built": env!("CODE_SYNC_BUILD_DATE"),
            "commit": env!("CODE_SYNC_GIT_HASH"),
            "schema": config::VERSION,
        },
        "command": command,
        "options": options,
        "workspace": *WS_FILE.lock().unwrap(),
        "started": started,
        "elapsed_ms": begun.elapsed().as_millis() as u64,
    });
    if let Some(e) = error {
        doc["error"] = serde_json::Value::String(e);
    }
    doc["data"] = DATA
        .lock()
        .unwrap()
        .take()
        .unwrap_or(serde_json::Value::Null);
    doc
}

/// `code-sync 1.0.0 (built 2026-10-19, commit 8f270a3)`: what `--version` prints, the first
/// line of `-h`, and the header of every command a person reads on a terminal (same as psm).
const VERSION_LINE: &str = concat!(
    "code-sync ",
    env!("CARGO_PKG_VERSION"),
    " (built ",
    env!("CODE_SYNC_BUILD_DATE"),
    ", commit ",
    env!("CODE_SYNC_GIT_HASH"),
    ")"
);

#[derive(Parser)]
#[command(
    name = "code-sync",
    version = concat!(env!("CARGO_PKG_VERSION"), " (built ", env!("CODE_SYNC_BUILD_DATE"), ", commit ", env!("CODE_SYNC_GIT_HASH"), ")"),
    disable_version_flag = true,
    before_help = VERSION_LINE,
    about = "Keep a set of git repositories cloned and up to date"
)]
struct Cli {
    /// Print version
    #[arg(short = 'v', long, action = clap::ArgAction::Version)]
    version: (),
    /// Workspace file to use (no walking up from cwd); bare `-c`: the `config` command
    #[arg(short = 'c', long, global = true, value_name = "FILE")]
    config: Option<PathBuf>,
    /// Registered workspace by path, name or id (`s1`); default: the one whose folder you are in. Bare `-w`: the `workspace` command
    #[arg(short = 'w', long, global = true, value_name = "PATH|NAME|ID")]
    workspace: Option<String>,
    /// Echo every git command with its folder (-VV: each outcome too)
    #[arg(short = 'V', long, global = true, action = clap::ArgAction::Count)]
    verbose: u8,
    /// Only errors
    #[arg(short = 'Q', long, global = true)]
    quiet: bool,
    /// Machine-readable output
    #[arg(long, global = true)]
    json: bool,
    /// Before the command: show what sync / push / add / move / remove / refresh would do, change nothing
    #[arg(long)]
    dry: bool,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

/// What `set` and `remove` act on besides names: flags from GitHub, the stored state, the
/// activity verdict; all within one owner when `--owner` is given. Combinable.
#[derive(Args, Debug, Default, Clone)]
pub struct Selectors {
    /// Every fork (`remove`: also turns include_forks off for the group)
    #[arg(long)]
    forks: bool,
    /// Every archived repo (`remove`: also turns include_archived off for the group)
    #[arg(long)]
    archived: bool,
    /// Repos no longer listed at their owner (= --state gone)
    #[arg(long)]
    gone: bool,
    /// Repos in this stored state (repeatable): `--state error --state diverged`
    #[arg(long, value_enum, value_name = "STATE")]
    state: Vec<State>,
    /// Repos with this activity verdict, as `list` shows it (repeatable)
    #[arg(long, value_name = "VERDICT", value_parser = ["active", "quiet", "stale", "archived", "unknown"])]
    verdict: Vec<String>,
    /// Only repos of this owner URL
    #[arg(long, value_name = "URL")]
    owner: Option<String>,
}

impl Selectors {
    fn any(&self) -> bool {
        self.forks
            || self.archived
            || self.gone
            || !self.state.is_empty()
            || !self.verdict.is_empty()
    }
}

#[derive(Subcommand)]
enum Cmd {
    /// Set up config: global settings plus a workspace for this folder (made the default)
    #[command(short_flag = 'I')]
    Init {
        /// Keep the workspace file in this folder (code-sync.toml) instead of the global config dir
        #[arg(long)]
        local: bool,
        /// Name of the global workspace file (default: folder name)
        #[arg(long, conflicts_with = "local")]
        name: Option<String>,
        /// Do not make it the default workspace
        #[arg(long, conflicts_with = "local")]
        no_default: bool,
        /// Workspace root (default: cwd)
        #[arg(long)]
        root: Option<PathBuf>,
        #[arg(long, value_enum)]
        auth: Option<Auth>,
        /// Format of the workspace file (default: toml)
        #[arg(long, value_enum)]
        format: Option<Format>,
    },
    /// Add repos to the workspace: repo URL, owner URL, local path, or --mine
    #[command(short_flag = 'a')]
    Add {
        /// https/git@/ssh URLs, or paths (one clone, or a folder of clones)
        #[arg(required_unless_present = "mine")]
        targets: Vec<String>,
        /// Your own repos and orgs (needs a token)
        #[arg(long, conflicts_with = "targets")]
        mine: bool,
        /// Folder depth to scan for a path
        #[arg(long, default_value_t = 1)]
        depth: usize,
        #[arg(long)]
        include_archived: bool,
        #[arg(long)]
        include_forks: bool,
        /// Clone path for the repos added now, instead of the workspace `structure`
        /// (placeholders {owner} {kind} {repo} {host}, or a fixed folder for one repo)
        #[arg(long, value_name = "PATTERN")]
        structure: Option<String>,
        /// Repos added now get `submodules = false`: no `git submodule update` after clone and pull
        #[arg(long)]
        no_submodules: bool,
        /// No prompts: clone new repos now
        #[arg(short, long)]
        yes: bool,
    },
    /// Move repos to another folder: `move NAMES... DIR` (= `--into DIR`) keeps each folder name, `--to PATH` is exact (one repo)
    #[command(short_flag = 'm')]
    Move {
        /// Repo names or current paths; without --into / --to the last word is the folder (DIR)
        #[arg(required = true, value_name = "NAME|DIR")]
        names: Vec<String>,
        /// Folder (relative to the workspace root, or absolute) that gets DIR/<folder name> per repo
        #[arg(long, value_name = "DIR", conflicts_with = "to")]
        into: Option<String>,
        /// Exact new path for one repo
        #[arg(long, value_name = "PATH")]
        to: Option<String>,
        /// Move the repos into another registered workspace (--into / --to are then relative to its root)
        #[arg(long, value_name = "NAME|PATH")]
        into_workspace: Option<String>,
        /// No confirmation
        #[arg(short, long)]
        yes: bool,
    },
    /// Set a repo's name, nickname or description ("" clears)
    Set {
        /// Repos by name, nickname, path or group (several allowed, except with --name)
        repos: Vec<String>,
        #[command(flatten)]
        sel: Selectors,
        /// New name, one repo only (refresh still knows the repo: it matches by URL)
        #[arg(long)]
        name: Option<String>,
        /// Short handle usable wherever a name is
        #[arg(long)]
        nickname: Option<String>,
        /// Label; `list` sorts by it and the label selects its repos on every command
        #[arg(long)]
        group: Option<String>,
        /// Text shown by `list --full`; kept on refresh once set by hand
        #[arg(long)]
        description: Option<String>,
        /// Run `git submodule update --init --recursive` after this repo's clone and pull (default true)
        #[arg(long, value_name = "true|false")]
        submodules: Option<bool>,
        /// Whether `sync` touches this repo (what the picker after `add --mine` / `refresh` sets)
        #[arg(long, value_name = "true|false")]
        sync: Option<bool>,
        /// `info` calls this repo active when its last push is at most N days old (default: settings, 90)
        #[arg(long, value_name = "N")]
        active_days: Option<u32>,
        /// ... quiet up to N days, stale after (default: settings, 365)
        #[arg(long, value_name = "N")]
        quiet_days: Option<u32>,
    },
    /// Rename a repo: `rename OLD NEW` is `set OLD --name NEW`
    Rename {
        /// Repo by name, nickname or path
        repo: String,
        /// New name (refresh still knows the repo: it matches by URL)
        name: String,
    },
    /// Drop repos from the workspace; clone folders stay unless --delete
    Remove {
        /// Repo names or paths
        names: Vec<String>,
        #[command(flatten)]
        sel: Selectors,
        /// Also delete the clone folder; only clean folders not ahead of upstream
        #[arg(long)]
        delete: bool,
        /// No confirmation
        #[arg(short, long)]
        yes: bool,
    },
    /// Clone missing repos and update the rest
    #[command(short_flag = 's')]
    Sync {
        /// Repo names (default: every repo with sync=true)
        names: Vec<String>,
        /// Include repos with sync=false
        #[arg(long)]
        all: bool,
        /// Never move a branch: fetch and report
        #[arg(long, conflicts_with = "pull")]
        fetch_only: bool,
        /// Fast-forward clean repos even if the workspace says fetch
        #[arg(long)]
        pull: bool,
        /// Parallel repos (1..32)
        #[arg(short = 'j', long)]
        concurrency: Option<usize>,
        /// Re-list GitHub groups first
        #[arg(long)]
        refresh: bool,
        /// No prompts: dirty repos get fetch only, new repos are cloned
        #[arg(short, long)]
        yes: bool,
    },
    /// Push committed changes: repos ahead of their upstream (plain push, never force)
    #[command(short_flag = 'p')]
    Push {
        /// Repo names (default: every repo with sync=true)
        names: Vec<String>,
        /// Include repos with sync=false
        #[arg(long)]
        all: bool,
        /// Trust the local ahead/behind counts (no git fetch first)
        #[arg(long)]
        no_fetch: bool,
        /// No confirmation
        #[arg(short, long)]
        yes: bool,
    },
    /// List the workspace's repos from the file: no git, no network
    #[command(visible_alias = "ls", short_flag = 'l')]
    List {
        /// Words (default: all rows): a row stays when any word is part of the repo's name,
        /// nickname, group or path (with --all also the workspace name or id), ignoring case
        names: Vec<String>,
        /// Every registered workspace: one table, workspace first (--json: one block per workspace)
        #[arg(long, visible_alias = "all-workspaces")]
        all: bool,
        /// Repo names, nicknames and groups only, one per line (what shell completion offers)
        #[arg(long = "names", hide = true)]
        names_only: bool,
        /// Column to sort by (`file` = the order in the workspace file)
        #[arg(long, value_enum, default_value_t = Order::Group)]
        order: Order,
        /// Sort ascending (the default)
        #[arg(long, conflicts_with = "desc")]
        asc: bool,
        /// Sort descending
        #[arg(long)]
        desc: bool,
        /// Add the description column
        #[arg(long)]
        full: bool,
    },
    /// One repo in depth: entry, verdict, live git state, local and remote commit, commits / authors / age, branches, submodules, GitHub counts, activity verdict
    #[command(short_flag = 'i')]
    Info {
        /// Repo by name, nickname, path, group, number (row in `list`), a URL / owner/repo (GitHub only when not in the workspace), or an owner URL (user / org: account, repos, forks, archived, activity)
        #[arg(required = true)]
        targets: Vec<String>,
        /// Run git fetch first, so behind / ahead are current
        #[arg(long)]
        fetch: bool,
        /// Skip GitHub: clone and workspace file only
        #[arg(long)]
        local: bool,
    },
    /// Show every repo now: branch, state (to upstream), tree (clean/dirty), ahead/behind, changes, last sync
    #[command(short_flag = 'S')]
    Status {
        names: Vec<String>,
        /// Run git fetch first
        #[arg(long)]
        fetch: bool,
        /// Only repos with local changes
        #[arg(long)]
        uncommitted: bool,
        /// Only repos behind upstream
        #[arg(long)]
        behind: bool,
        /// Add the description column
        #[arg(long)]
        full: bool,
    },
    /// Re-list GitHub groups: add new repos, mark gone ones
    #[command(short_flag = 'r')]
    Refresh {
        /// Offer repos dropped by `remove` again
        #[arg(long)]
        removed: bool,
        /// Enable and clone new repos without asking
        #[arg(short, long)]
        yes: bool,
    },
    /// Turn repos on and off (opens the TUI)
    Select,
    /// Terminal dashboard (same as running without a command)
    Tui,
    /// Registered workspaces: pick one for the dashboard (bare `-w` in a terminal), list (`-w -l`), default, rename
    Workspace {
        #[command(subcommand)]
        cmd: Option<WsCmd>,
    },
    /// Shell completion script to stdout (bash, zsh, fish); named after the binary you run it from
    #[command(short_flag = 'C')]
    Completions {
        #[arg(value_enum)]
        shell: Shell,
    },
    /// After install or upgrade: files to the current schema, completions for code-sync and csync
    #[command(short_flag = 'u')]
    Update {
        /// Shell to write completions for (default: $SHELL)
        #[arg(long, value_enum)]
        shell: Option<Shell>,
    },
    /// Last sync runs
    #[command(short_flag = 'H')]
    History {
        #[arg(short, default_value_t = 20)]
        n: usize,
    },
    /// Where the files are: settings, workspaces dir, the current and the default workspace (also bare `-c`)
    Config,
    /// The workspace's event log: what changed and when (also `--log`)
    #[command(long_flag = "log")]
    Log {
        /// Last N lines (0: all)
        #[arg(short, default_value_t = 20)]
        n: usize,
        /// Only the file path
        #[arg(long, conflicts_with = "set")]
        path: bool,
        /// Store a log file in the workspace file: relative to its folder, or absolute; "" turns the log off, "default" the default back
        #[arg(long, value_name = "PATH")]
        set: Option<String>,
    },
    /// Common questions and the command that answers each (docs/FAQ.md)
    ///
    /// Words filter the list, every word must match, ignoring case: `code-sync faq token`;
    /// a number picks one row: `code-sync faq 2.3`.
    #[command(short_flag = 'f')]
    Faq {
        /// Words (or a row number) every shown row must contain
        words: Vec<String>,
    },
}

/// The shells the scripts are generated and patched for (`clap_complete` knows more, but
/// `update` and the fixes in `completion_script` cover these three).
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
enum Shell {
    Bash,
    Zsh,
    Fish,
}

impl Shell {
    fn clap(self) -> clap_complete::Shell {
        match self {
            Shell::Bash => clap_complete::Shell::Bash,
            Shell::Zsh => clap_complete::Shell::Zsh,
            Shell::Fish => clap_complete::Shell::Fish,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Shell::Bash => "bash",
            Shell::Zsh => "zsh",
            Shell::Fish => "fish",
        }
    }
    /// From `$SHELL`, when it is one of the three.
    fn from_env() -> Option<Shell> {
        match clap_complete::Shell::from_env()? {
            clap_complete::Shell::Bash => Some(Shell::Bash),
            clap_complete::Shell::Zsh => Some(Shell::Zsh),
            clap_complete::Shell::Fish => Some(Shell::Fish),
            _ => None,
        }
    }
}

#[derive(Subcommand)]
enum WsCmd {
    /// Every registered workspace with its id, name, root (`-w -l`; a bare `-w` in a terminal picks one for the dashboard)
    #[command(short_flag = 'l')]
    List {
        /// Ids and names only, one per line (what shell completion offers after -w)
        #[arg(long, hide = true)]
        names: bool,
    },
    /// Set (or show) the default workspace: the one used outside any workspace folder
    #[command(
        short_flag = 'd',
        visible_short_flag_alias = 'a',
        visible_aliases = ["activate", "switch"]
    )]
    Default {
        target: Option<String>,
        #[arg(long)]
        clear: bool,
    },
    /// Give the ids out again in registry order, closing the gaps removed workspaces left (`s1 s3` -> `s1 s2`)
    #[command(short_flag = 'n')]
    Renumber,
    /// Rename a global workspace: its file, history and registry entry (a --local one is named by its folder)
    #[command(short_flag = 'r')]
    Rename {
        /// Current name or path
        old: String,
        /// New name
        new: String,
    },
}

fn main() -> std::process::ExitCode {
    // `code-sync ls | head`: a closed pipe is not a crash. println! panics on EPIPE and
    // std has no stable SIGPIPE knob, so the panic is caught here instead.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info
            .payload()
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| info.payload().downcast_ref::<&str>().copied())
            .unwrap_or("");
        if msg.contains("Broken pipe") {
            std::process::exit(0);
        }
        default_hook(info);
    }));
    let begun = std::time::Instant::now();
    let started = code_sync::now();
    let cmd = Cli::command();
    // `-w` is the selector (`-w lab -l`) and, bare, the `workspace` command (`-w`, `-w -l`,
    // `-w -d s1`): clap cannot give one letter to both, so a `-w` that has no value and comes
    // right after the leading flags (`--json -w`) is rewritten to the command's name.
    let mut args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let is_flag = |a: &std::ffi::OsString| a.to_string_lossy().starts_with('-');
    let leading = args.iter().skip(1).take_while(|a| is_flag(a)).count();
    // likewise a bare `-c` / `--config` is the `config` command (where the files are)
    let bare = |j: usize, flag: &str| args[j] == flag && args.get(j + 1).is_none_or(is_flag);
    if let Some(j) = (1..=leading).find(|&j| bare(j, "-w")) {
        args[j] = "workspace".into();
    } else if let Some(j) = (1..=leading).find(|&j| bare(j, "-c") || bare(j, "--config")) {
        args[j] = "config".into();
    }
    let matches = cmd.clone().get_matches_from(&args);
    let (command, options) = given(&cmd, &matches);
    let cli =
        <Cli as clap::FromArgMatches>::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());
    JSON.store(cli.json, Ordering::Relaxed);
    let (code, error) = match real_main(cli) {
        Ok(code) => (code, None),
        Err(e) => {
            eprintln!("error: {e:#}");
            (std::process::ExitCode::from(2), Some(format!("{e:#}")))
        }
    };
    if json_mode() {
        println!(
            "{}",
            serde_json::to_string_pretty(&envelope(&command, options, &started, begun, error))
                .unwrap_or_default()
        );
    }
    code
}

fn real_main(mut cli: Cli) -> Result<std::process::ExitCode> {
    git::VERBOSITY.store(cli.verbose, Ordering::Relaxed);
    // Every command a person reads opens with the version line; data for pipes and scripts
    // `-c bash`: a shell name where a workspace file belongs is almost always `-C` mistyped
    if let Some(p) = &cli.config
        && ["bash", "zsh", "fish"].contains(&p.to_string_lossy().as_ref())
        && !p.exists()
    {
        bail!(
            "-c takes a workspace file; for the {} completion script use `code-sync -C {}` (capital C)",
            p.display(),
            p.display()
        );
    }
    // (--json, a redirected stdout, completion scripts, `log --path`) and the dashboard stay
    // clean, and -Q is quiet.
    let data_only = matches!(
        cli.cmd,
        None | Some(Cmd::Tui)
            | Some(Cmd::Select)
            | Some(Cmd::Completions { .. })
            | Some(Cmd::Workspace { cmd: None })
    ) || matches!(cli.cmd, Some(Cmd::Log { path: true, .. }));
    if !cli.json && !cli.quiet && !data_only && std::io::stdout().is_terminal() {
        println!("{VERSION_LINE}\n");
    }
    let global = config::load_global()?;
    let cwd = std::env::current_dir()?;
    let ok = std::process::ExitCode::SUCCESS;
    let open = |global: &Global| -> Result<Workspace> {
        // outside every workspace tree: a terminal gets the picker, scripts the default
        let f = match config::resolve_explicit(
            global,
            cli.config.as_deref(),
            cli.workspace.as_deref(),
            &cwd,
        )? {
            Some(f) => f,
            None => choose_workspace(global, cli.json || cli.quiet)?,
        };
        *WS_FILE.lock().unwrap() = Some(f.clone());
        Workspace::load(&f)
    };
    // `rename OLD NEW` is `set OLD --name NEW`; the JSON envelope still says `rename`
    if let Some(Cmd::Rename { repo, name }) = &mut cli.cmd {
        cli.cmd = Some(Cmd::Set {
            repos: vec![std::mem::take(repo)],
            sel: Selectors::default(),
            name: Some(std::mem::take(name)),
            nickname: None,
            group: None,
            description: None,
            submodules: None,
            sync: None,
            active_days: None,
            quiet_days: None,
        });
    }
    match cli.cmd {
        None | Some(Cmd::Tui) | Some(Cmd::Select) if cli.json => {
            // no terminal UI in JSON mode: the workspace listing instead
            let ws = open(&global)?;
            jdata(list_ws(
                &ws,
                &global,
                &[],
                (Order::Group, false, false),
                true,
            )?);
            Ok(ok)
        }
        None | Some(Cmd::Tui) | Some(Cmd::Select) => {
            let ws = match open(&global) {
                Ok(ws) => ws,
                Err(e) if cli.cmd.is_none() => {
                    workspace_list(&global, cli.json)?;
                    eprintln!("{e}");
                    return Ok(ok);
                }
                Err(e) => return Err(e),
            };
            tui::run(ws, global, cli.dry)?;
            Ok(ok)
        }
        Some(Cmd::Init {
            local,
            name,
            no_default,
            root,
            auth,
            format,
        }) => {
            let root = root.map(|r| cwd.join(r)).unwrap_or(cwd.clone());
            let root = root
                .canonicalize()
                .with_context(|| format!("{}: not a folder", root.display()))?;
            let mut global = global;
            let gp = config::global_path();
            if !gp.is_file() {
                config::save_global(&global)?;
                jset("created_settings", true);
                if !cli.quiet {
                    say!("created {}", gp.display());
                }
            }
            let fmt = format.or(global.defaults.format).unwrap_or(Format::Toml);
            let explicit = name.is_some();
            let base = name.unwrap_or_else(|| {
                root.file_name()
                    .map(|f| f.to_string_lossy().to_string())
                    .unwrap_or_else(|| "root".into())
            });
            let covers = |f: &Path| -> Result<Option<Workspace>> {
                let ws = Workspace::load(f)?;
                let have = ws.root().canonicalize().unwrap_or(ws.root());
                Ok((have == root).then_some(ws))
            };
            let mut ws = if local {
                match config::workspace_in(&root) {
                    Some(f) => covers(&f)?
                        .with_context(|| format!("{}: belongs to another root", f.display()))?,
                    None => {
                        Workspace::create_at(&root.join(format!("code-sync.{}", fmt.ext())), &root)
                    }
                }
            } else {
                // folder name, then <name>-2, -3 ... until a free file or one that already covers root
                let dir = config::workspaces_dir();
                let mut n = 1;
                loop {
                    let name = if n == 1 {
                        base.clone()
                    } else {
                        format!("{base}-{n}")
                    };
                    match config::pick_file(&dir, &name, fmt) {
                        None => {
                            break Workspace::create_at(
                                &dir.join(format!("{name}.{}", fmt.ext())),
                                &root,
                            );
                        }
                        Some(f) => {
                            if let Some(ws) = covers(&f)? {
                                break ws;
                            }
                            if explicit {
                                bail!(
                                    "{}: workspace {name:?} already covers another folder; pick another --name",
                                    f.display()
                                );
                            }
                            n += 1;
                        }
                    }
                }
            };
            if let Some(a) = auth {
                ws.data.opts.auth = Some(a);
            }
            ws.save()?;
            let file = ws.file.canonicalize()?;
            *WS_FILE.lock().unwrap() = Some(file.clone());
            if !global.workspaces.contains(&file) {
                global.workspaces.push(file.clone());
                global.assign_ids();
            }
            if !local && !no_default {
                global.default_workspace = Some(file.clone());
            }
            config::save_global(&global)?;
            jset("settings", &gp);
            jset("workspace", &file);
            jset("root", &root);
            jset("default", global.default_workspace.as_ref() == Some(&file));
            if ws.repo_count() == 0 {
                ws.log(
                    "init",
                    &format!("workspace created, root {}", root.display()),
                );
            }
            if !cli.quiet {
                let mark = if global.default_workspace.as_ref() == Some(&file) {
                    " (default)"
                } else {
                    ""
                };
                say!("workspace {}{mark}", file.display());
                say!("root      {}", root.display());
                say!("next: code-sync add <url|path>...   then: code-sync sync");
                if local {
                    say!(
                        "tip: add code-sync.history.json to .gitignore (sync run log, rewritten every run)"
                    );
                }
            }
            Ok(ok)
        }
        Some(Cmd::Add {
            targets,
            mine,
            depth,
            include_archived,
            include_forks,
            structure,
            no_submodules,
            yes,
        }) => {
            let mut ws = open(&global)?;
            let mut opts = ws.opts(&global);
            if structure.is_some() {
                opts.structure = structure;
            }
            let filters = config::Filters {
                include_archived,
                include_forks,
            };
            let mut new = vec![];
            if mine {
                new = init_mine(&mut ws, &opts, filters, yes)?;
            }
            for t in &targets {
                new.extend(add_target(&mut ws, t, &opts, filters, depth, &cwd)?);
            }
            if no_submodules {
                for r in ws.repos_mut().filter(|r| new.contains(&r.name)) {
                    r.submodules = false;
                }
            }
            let rows: Vec<serde_json::Value> = ws
                .repos()
                .filter(|r| new.contains(&r.name))
                .map(|r| serde_json::json!({"name": r.name, "path": r.path, "url": r.url, "fork": r.fork, "archived": r.archived, "pushed_at": r.pushed_at}))
                .collect();
            jset("new", &rows);
            if cli.dry {
                for r in ws.repos().filter(|r| new.contains(&r.name)) {
                    say!(
                        "{:<6} {:<40} {:<13} {}",
                        "add",
                        r.name,
                        r.kind_label(),
                        r.path
                    );
                }
                return Ok(ok);
            }
            ws.save()?;
            if !new.is_empty() {
                let what = if mine {
                    "--mine".to_string()
                } else {
                    targets.join(" ")
                };
                ws.log(
                    "add",
                    &format!("{} new: {} ({what})", new.len(), new.join(", ")),
                );
            }
            if !cli.quiet {
                report_count(&ws, new.len());
            }
            offer_clone(ws, &global, yes, cli.quiet, cli.json)
        }
        Some(Cmd::Move {
            mut names,
            mut into,
            to,
            into_workspace,
            yes,
        }) => {
            // `move alpha beta vendor` is `move alpha beta --into vendor`
            if into.is_none() && to.is_none() {
                if names.len() < 2 {
                    bail!(
                        "where to? `move {} DIR` (or --into DIR, --to PATH)",
                        names.join(" ")
                    );
                }
                into = names.pop();
                jset("into", &into);
            }
            let mut ws = open(&global)?;
            let load_ws = |n: &str| -> Result<Workspace> {
                let f = config::resolve(&global, None, Some(n), &cwd)?;
                if f == ws.file {
                    bail!("{n:?} is the current workspace");
                }
                Workspace::load(&f)
            };
            let mut dst = into_workspace.as_deref().map(load_ws).transpose()?;
            // not in this workspace: when one other registered workspace holds every name, that
            // one is the source and this one (or --into-workspace) the destination
            let mut from_ws = None;
            let keys = match ws.resolve_repos(&names) {
                Ok(keys) => keys,
                Err(e) => {
                    let here = config::registry_name(&ws.file);
                    let owner = global.workspaces.iter().find_map(|w| {
                        let f = config::registry_file(w)?;
                        if f == ws.file {
                            return None;
                        }
                        let o = Workspace::load(&f).ok()?;
                        let keys = o.resolve_repos(&names).ok()?;
                        Some((config::registry_name(w), o, keys))
                    });
                    let Some((there, other, keys)) = owner else {
                        return Err(e);
                    };
                    say!(
                        "{} belongs to workspace [{there}]; moving it to workspace [{here}]",
                        bracketed(&names)
                    );
                    jset("from_workspace", &other.file);
                    if dst.is_none() {
                        dst = Some(ws);
                    }
                    ws = other;
                    from_ws = Some(there);
                    keys
                }
            };
            if to.is_some() && keys.len() != 1 {
                bail!("--to takes exactly one repo; use --into DIR for several");
            }
            let selected: Vec<&Repo> = keys
                .iter()
                .filter_map(|k| ws.repos().find(|r| &r.path == k))
                .collect();
            if dst.is_none() {
                // target outside this workspace's root: another workspace's folder, or nowhere
                let root = config::normalize(&std::path::absolute(ws.root())?);
                let target =
                    config::normalize(&root.join(to.as_deref().or(into.as_deref()).unwrap_or(".")));
                if !target.starts_with(&root) {
                    let owner = global.workspaces.iter().find_map(|w| {
                        let f = config::registry_file(w)?;
                        let o = Workspace::load(&f).ok()?;
                        let oroot = config::normalize(&std::path::absolute(o.root()).ok()?);
                        (f != ws.file && target.starts_with(&oroot))
                            .then_some((config::registry_name(w), o))
                    });
                    match owner {
                        Some((name, o)) => {
                            say!(
                                "{} is inside workspace [{name}] ({})",
                                target.display(),
                                o.root().display()
                            );
                            if yes
                                || cli.dry
                                || confirm(
                                    &format!("Move the repos into workspace [{name}]?"),
                                    true,
                                )
                            {
                                dst = Some(o);
                            } else if !confirm(
                                "Keep them in this workspace, outside its folder?",
                                false,
                            ) {
                                return Ok(ok);
                            }
                        }
                        None => {
                            say!(
                                "warning: {} is outside this workspace's folder ({}); the code will no longer live under it",
                                target.display(),
                                root.display()
                            );
                            if !yes && !cli.dry && !confirm("Proceed anyway?", false) {
                                return Ok(ok);
                            }
                        }
                    }
                }
            }
            let dst_root = dst.as_ref().map(|d| d.root()).unwrap_or_else(|| ws.root());
            let plan =
                sync::move_plan(&ws, dst.as_ref(), &selected, into.as_deref(), to.as_deref());
            // across workspaces both sides carry their workspace: `lab:alpha -> vendor:alpha`;
            // when the folder itself stays put only the entry changes hands, and the line says so
            let (src_tag, tag) = match &dst {
                Some(d) => (
                    format!("{}:", config::registry_name(&ws.file)),
                    format!("{}:", config::registry_name(&d.file)),
                ),
                None => (String::new(), String::new()),
            };
            if let Some(d) = &dst {
                jset("into_workspace", &d.file);
            }
            jset("plan", &plan);
            let abs = |root: &Path, p: &str| {
                config::normalize(&std::path::absolute(root.join(p)).unwrap_or_default())
            };
            for p in &plan {
                match &p.skip {
                    Some(why) => say!("{:<6} {:<40} {why}", "skip", p.name),
                    None if dst.is_none() => {
                        say!("{:<6} {:<40} {} -> {}", "move", p.name, p.from, p.to)
                    }
                    None => {
                        // across workspaces: the entry's move (paths relative to each root) and
                        // what happens to the folder on disk, one labelled line each
                        say!("{:<6} {}", "move", p.name);
                        say!("{:<10} {src_tag}{} -> {tag}{}", "workspace:", p.from, p.to);
                        let (from, to) = (abs(&ws.root(), &p.from), abs(&dst_root, &p.to));
                        if from == to {
                            say!("{:<10} stays, entry moves", "folder:");
                        } else if from.exists() {
                            say!("{:<10} {} -> {}", "folder:", from.display(), to.display());
                        } else {
                            say!("{:<10} not cloned, entry only", "folder:");
                        }
                    }
                }
            }
            let todo = plan.iter().filter(|p| p.skip.is_none()).count();
            jset("skipped", plan.len() - todo);
            if cli.dry || todo == 0 {
                return Ok(if plan.len() > todo {
                    std::process::ExitCode::from(1)
                } else {
                    ok
                });
            }
            let what = bracketed(
                &plan
                    .iter()
                    .filter(|p| p.skip.is_none())
                    .map(|p| p.name.clone())
                    .collect::<Vec<_>>(),
            );
            let q = match (&dst, &from_ws) {
                (Some(d), Some(src)) => format!(
                    "Change the workspace of {what} from [{src}] to [{}]?",
                    config::registry_name(&d.file)
                ),
                (Some(d), None) => format!(
                    "Move {what} into workspace [{}]?",
                    config::registry_name(&d.file)
                ),
                (None, _) => format!("Move {what}?"),
            };
            if !yes && !confirm(&q, true) {
                return Ok(ok);
            }
            let moved = sync::move_repos(&mut ws, dst.as_mut(), &plan)?;
            jset("moved", moved);
            if !cli.quiet {
                say!("{moved} repos moved, {} skipped", plan.len() - todo);
            }
            Ok(if plan.len() > todo {
                std::process::ExitCode::from(1)
            } else {
                ok
            })
        }
        Some(Cmd::Rename { .. }) => unreachable!("rewritten to `set --name` above"),
        Some(Cmd::Set {
            repos,
            sel,
            name,
            nickname,
            group,
            description,
            submodules,
            sync,
            active_days,
            quiet_days,
        }) => {
            let mut ws = open(&global)?;
            let base_activity = ws.opts(&global).activity();
            if name.is_none()
                && nickname.is_none()
                && group.is_none()
                && description.is_none()
                && submodules.is_none()
                && sync.is_none()
                && active_days.is_none()
                && quiet_days.is_none()
            {
                bail!(
                    "nothing to set: give --name, --nickname, --group, --description, --submodules, --sync, --active-days or --quiet-days"
                );
            }
            let keys = select_paths(&ws, &global, &repos, &sel)?;
            if (name.is_some() || nickname.is_some()) && keys.len() != 1 {
                bail!("--name and --nickname take exactly one repo");
            }
            let mut changes = vec![];
            let mut rows: Vec<[String; 6]> = vec![];
            for key in &keys {
                let no = ws.list_no(key);
                let r = ws.find_repo_mut(key).expect("resolved above");
                let was = r.name.clone();
                if let Some(n) = &name {
                    if n.is_empty() {
                        bail!("--name cannot be empty");
                    }
                    changes.push(format!("{was} name {was:?} -> {n:?}"));
                    r.name = n.clone();
                }
                if let Some(k) = &nickname {
                    changes.push(format!(
                        "{was} nickname {:?} -> {k:?}",
                        r.nickname.as_deref().unwrap_or("")
                    ));
                    r.nickname = (!k.is_empty()).then_some(k.clone());
                }
                if let Some(g) = &group {
                    changes.push(format!(
                        "{was} group {:?} -> {g:?}",
                        r.group.as_deref().unwrap_or("")
                    ));
                    r.group = (!g.is_empty()).then_some(g.clone());
                }
                if let Some(d) = &description {
                    changes.push(format!(
                        "{was} description {:?} -> {d:?}",
                        r.description.short
                    ));
                    r.description_custom = !d.is_empty();
                    r.description.short = d.clone();
                }
                if let Some(s) = submodules {
                    changes.push(format!("{was} submodules {} -> {s}", r.submodules));
                    r.submodules = s;
                }
                if let Some(s) = sync {
                    changes.push(format!("{was} sync {} -> {s}", r.sync));
                    r.sync = s;
                }
                if active_days.is_some() || quiet_days.is_some() {
                    let old = r.activity.unwrap_or(base_activity);
                    let new = config::Activity {
                        active_days: active_days.unwrap_or(old.active_days),
                        quiet_days: quiet_days.unwrap_or(old.quiet_days),
                    };
                    changes.push(format!(
                        "{was} activity {}/{} -> {}/{} days",
                        old.active_days, old.quiet_days, new.active_days, new.quiet_days
                    ));
                    r.activity = Some(new);
                }
                jpush(
                    "repos",
                    serde_json::json!({"name": r.name, "nickname": r.nickname, "group": r.group, "description": r.description.short, "submodules": r.submodules, "sync": r.sync, "path": r.path}),
                );
                rows.push([
                    format!("#{no}"),
                    if r.sync { "yes" } else { "no" }.into(),
                    r.group.clone().unwrap_or("-".into()),
                    r.name.clone(),
                    r.nickname.clone().unwrap_or("-".into()),
                    r.description.short.clone(),
                ]);
            }
            // the rows as they are now: `#no  sync  group  name  nickname  description`, columns
            // as wide as their longest value
            let w: Vec<usize> = (0..5)
                .map(|i| rows.iter().map(|r| r[i].len()).max().unwrap_or(0))
                .collect();
            for r in &rows {
                say!(
                    "{:<w0$}  {:<w1$}  {:<w2$}  {:<w3$}  {:<w4$}  {}",
                    r[0],
                    r[1],
                    r[2],
                    r[3],
                    r[4],
                    r[5],
                    w0 = w[0],
                    w1 = w[1],
                    w2 = w[2],
                    w3 = w[3],
                    w4 = w[4]
                );
            }
            if cli.dry {
                return Ok(ok); // the rows above are the plan; nothing written
            }
            ws.save()?;
            for c in changes {
                ws.log("set", &c);
            }
            Ok(ok)
        }
        Some(Cmd::Remove {
            names,
            sel,
            delete,
            yes,
        }) => {
            let dry_run = cli.dry;
            let mut ws = open(&global)?;
            let group_url = sel
                .owner
                .as_deref()
                .map(|u| github::parse_url(u).map(|t| t.https_url()))
                .transpose()?;
            let in_group = |g: &&config::Group| group_url.as_ref().is_none_or(|u| &g.url == u);
            let paths = select_paths(&ws, &global, &names, &sel)?;
            let selected: Vec<&Repo> = ws.repos().filter(|r| paths.contains(&r.path)).collect();
            let mut plan = sync::remove_plan(&ws, &selected, delete);
            jset("plan", &plan);
            jset("skipped", plan.iter().filter(|p| p.skip.is_some()).count());
            if dry_run || !cli.quiet {
                for p in &plan {
                    let (what, tail) = match &p.skip {
                        Some(why) => ("skip", why.clone()),
                        None if p.delete => ("delete", p.path.clone()),
                        None => ("remove", "entry only".into()),
                    };
                    say!("{what:<6} {}  {tail}", remove_row(p));
                }
            }
            if dry_run {
                return Ok(ok);
            }
            let todo = plan.iter().filter(|p| p.skip.is_none()).count();
            let dels = plan.iter().filter(|p| p.delete).count();
            if todo == 0 {
                if !cli.quiet {
                    say!("nothing to remove");
                }
                return Ok(if plan.is_empty() {
                    ok
                } else {
                    std::process::ExitCode::from(1)
                });
            }
            // every planned repo checked; unchecking keeps it (entry and folder)
            if !yes {
                let rows: Vec<(String, String)> = plan
                    .iter()
                    .filter(|p| p.skip.is_none())
                    .map(|p| {
                        let how = if p.delete {
                            "delete folder"
                        } else {
                            "entry only"
                        };
                        (p.path.clone(), format!("{}  {how}", remove_row(p)))
                    })
                    .collect();
                let all: Vec<String> = rows.iter().map(|(k, _)| k.clone()).collect();
                let keep = pick(
                    &format!(
                        "{todo} repos to remove ({dels} folders deleted). [x] = remove; space unchecks a repo to keep it; enter shows the yes/no; esc cancels"
                    ),
                    rows,
                    &all,
                )?;
                plan.retain(|p| p.skip.is_some() || keep.contains(&p.path));
                if keep.is_empty() {
                    if !cli.quiet {
                        say!("nothing to remove");
                    }
                    return Ok(ok);
                }
                let dels = plan.iter().filter(|p| p.delete).count();
                let q = match dels {
                    0 => format!("Remove {} repos from the workspace?", keep.len()),
                    _ => format!(
                        "Remove {} repos from the workspace and delete {dels} clone folders?",
                        keep.len()
                    ),
                };
                if !confirm(&q, dels == 0) {
                    return Ok(ok);
                }
            }
            let todo = plan.iter().filter(|p| p.skip.is_none()).count();
            // keep refresh / re-add from listing them again
            for g in ws.data.groups.iter_mut() {
                if !in_group(&&*g) {
                    continue;
                }
                if let Some(f) = g.filters.as_mut() {
                    if sel.forks {
                        f.include_forks = false;
                    }
                    if sel.archived {
                        f.include_archived = false;
                    }
                }
            }
            let (removed, deleted) = sync::remove(&mut ws, &plan)?;
            jset("removed", removed);
            jset("deleted", deleted);
            if !cli.quiet {
                say!(
                    "{removed} repos removed, {deleted} folders deleted, {} skipped",
                    plan.len() - todo
                );
            }
            Ok(if plan.len() > todo {
                std::process::ExitCode::from(1)
            } else {
                ok
            })
        }
        Some(Cmd::Sync {
            names,
            all,
            fetch_only,
            pull,
            concurrency,
            refresh,
            yes,
        }) => {
            let mut ws = open(&global)?;
            let opts = ws.opts(&global);
            if refresh && !cli.dry {
                let new = do_refresh(&mut ws, &opts, yes, false)?;
                ws.save()?;
                if !cli.quiet && !new.is_empty() {
                    say!("{} new repos", new.len());
                }
            }
            let mode = if fetch_only {
                SyncMode::Fetch
            } else if pull {
                SyncMode::Pull
            } else {
                opts.sync_mode()
            };
            run_sync(
                ws,
                &global,
                names,
                all,
                mode,
                concurrency,
                cli.dry,
                yes,
                cli.quiet,
                cli.json,
            )
        }
        Some(Cmd::Push {
            names,
            all,
            no_fetch,
            yes,
        }) => {
            let dry_run = cli.dry;
            let ws = open(&global)?;
            ws.resolve_repos(&names)?;
            let selected = sync::select(&ws, &names, all);
            let plan = sync::push_plan(&ws, &selected, !no_fetch);
            let todo: Vec<sync::PushPlanned> =
                plan.iter().filter(|p| p.skip.is_none()).cloned().collect();
            jset("plan", &plan);
            if dry_run {
                for p in &plan {
                    match &p.skip {
                        Some(why) => say!("{:<6} {:<40} {why}", "skip", p.name),
                        None => say!("{:<6} {:<40} +{}", "push", p.name, p.ahead),
                    }
                }
                return Ok(ok);
            }
            if todo.is_empty() {
                if !cli.quiet {
                    say!("nothing to push");
                }
                return Ok(ok);
            }
            // one repo at a time: its plan line, the commits that would go, one question;
            // -y pushes every one without asking, a skipped repo is reported like a plan skip
            let mut chosen = vec![];
            for p in todo {
                say!("{:<6} {:<40} +{}", "push", p.name, p.ahead);
                if let Some(r) = ws.repos().find(|r| r.path == p.path) {
                    for line in git::log_range(&ws.repo_dir(r), "@{u}", "HEAD") {
                        say!("       {line}");
                    }
                }
                let n = p.ahead;
                if yes || confirm(&format!("Push [{}] ({n} commits)?", p.name), true) {
                    chosen.push(p);
                } else {
                    say!("{:<6} {:<40} not pushed, your answer", "skip", p.name);
                }
            }
            jset(
                "pushed_names",
                chosen.iter().map(|p| p.name.clone()).collect::<Vec<_>>(),
            );
            if chosen.is_empty() {
                say!("nothing pushed");
                return Ok(ok);
            }
            let todo = chosen;
            let (tx, rx) = mpsc::channel();
            let (quiet, json) = (cli.quiet, cli.json);
            let printer = std::thread::spawn(move || print_events(rx, quiet, json));
            sync::push(&ws, &todo, &tx);
            drop(tx);
            let failed = printer.join().unwrap_or(0);
            Ok(if failed > 0 {
                std::process::ExitCode::from(1)
            } else {
                ok
            })
        }
        Some(Cmd::List {
            names,
            all,
            names_only,
            order,
            asc: _,
            desc,
            full,
        }) => {
            if names_only {
                let ws = open(&global)?;
                let mut words: Vec<String> = ws
                    .repos()
                    .flat_map(|r| {
                        [Some(r.name.clone()), r.nickname.clone(), r.group.clone()]
                            .into_iter()
                            .flatten()
                    })
                    .collect();
                words.sort();
                words.dedup();
                jdata(&words);
                for w in words {
                    say!("{w}");
                }
                return Ok(ok);
            }
            let sort = (order, desc, full);
            if !all {
                let ws = open(&global)?;
                let v = list_ws(&ws, &global, &names, sort, cli.json)?;
                if cli.json {
                    jdata(v);
                }
                return Ok(ok);
            }
            // every workspace: JSON keeps one block each; text is one table, workspace first,
            // the workspaces in registry order and each one's rows in `--order`
            let mut blocks = vec![];
            let mut loaded: Vec<(String, Workspace)> = vec![];
            for w in &global.workspaces {
                let name = config::registry_name(w);
                match config::registry_file(w).map(|f| Workspace::load(&f)) {
                    Some(Ok(ws)) => loaded.push((name, ws)),
                    other => {
                        let why = match other {
                            Some(Err(e)) => format!("{e:#}"),
                            _ => "no workspace file".into(),
                        };
                        blocks
                            .push(serde_json::json!({"workspace": name, "file": w, "error": why}));
                        say!("workspace {name}: {why}");
                    }
                }
            }
            // words filter across workspaces: the workspace's name and id count as well
            let ids = config::registry_ids(&global);
            let mut rows: Vec<(&str, &Workspace, &Repo)> = vec![];
            for ((name, ws), id) in loaded.iter().zip(&ids) {
                let mine = list_rows(ws, &names, order, desc, &[name, id]);
                if cli.json {
                    blocks.push(list_block(ws, &global, &mine));
                }
                rows.extend(mine.into_iter().map(|r| (name.as_str(), ws, r)));
            }
            if cli.json {
                jdata(blocks);
            } else if rows.is_empty() && !names.is_empty() {
                say!("no repo or workspace matches {:?}", names.join(" "));
            } else {
                print_table(&rows, &global, full, true);
            }
            Ok(ok)
        }
        Some(Cmd::Info {
            targets,
            fetch,
            local,
        }) => {
            // URLs only (`info https://github.com/example-corp/alpha`): GitHub is the subject.
            // Without `-w` and outside every tree, the workspace that has the URL (if any) is
            // the context; none has it: no workspace, the settings' defaults, no picker
            let urls_only = targets.iter().all(|t| github::parse_url(t).is_ok());
            let explicit = config::resolve_explicit(
                &global,
                cli.config.as_deref(),
                cli.workspace.as_deref(),
                &cwd,
            )?;
            let ws = match explicit {
                None if urls_only => workspace_holding(&global, &targets)
                    .map(|f| {
                        *WS_FILE.lock().unwrap() = Some(f.clone());
                        Workspace::load(&f)
                    })
                    .transpose()?,
                _ => Some(open(&global)?),
            };
            info(ws.as_ref(), &global, &targets, fetch, local)?;
            Ok(ok)
        }
        Some(Cmd::Status {
            names,
            fetch,
            uncommitted,
            behind,
            full,
        }) => {
            let ws = open(&global)?;
            status(&ws, &names, fetch, uncommitted, behind, full, cli.json)?;
            Ok(ok)
        }
        Some(Cmd::Refresh { removed, yes }) => {
            let mut ws = open(&global)?;
            let opts = ws.opts(&global);
            let new = do_refresh(&mut ws, &opts, yes || cli.dry, removed)?;
            if !cli.dry {
                let gone: Vec<&str> = ws
                    .repos()
                    .filter(|r| r.state == State::Gone)
                    .map(|r| r.name.as_str())
                    .collect();
                ws.log(
                    "refresh",
                    &format!("new: {}; gone: {}", new.join(", "), gone.join(", ")),
                );
            }
            jset("new", &new);
            jset(
                "gone",
                ws.repos()
                    .filter(|r| r.state == State::Gone)
                    .map(|r| r.name.clone())
                    .collect::<Vec<_>>(),
            );
            jset(
                "removed_hidden",
                ws.data
                    .groups
                    .iter()
                    .map(|g| g.removed.len())
                    .sum::<usize>(),
            );
            if !cli.dry {
                ws.save()?;
            }
            if !cli.quiet {
                // one line per new / gone repo, with the day of its last push: a name alone
                // does not say whether a repo is worth syncing
                for r in ws.repos() {
                    let what = if new.contains(&r.name) {
                        "new"
                    } else if r.state == State::Gone {
                        "gone"
                    } else {
                        continue;
                    };
                    say!(
                        "{what:<6} {:<40} {:<13} {:<10} {}",
                        r.name,
                        r.kind_label(),
                        pushed_day(r),
                        r.path
                    );
                }
                let hidden: usize = ws.data.groups.iter().map(|g| g.removed.len()).sum();
                say!(
                    "{} new, {} gone, {hidden} removed (hidden; `refresh --removed` offers them)",
                    new.len(),
                    ws.repos().filter(|r| r.state == State::Gone).count()
                );
            }
            if cli.dry {
                return Ok(ok);
            }
            if yes && !new.is_empty() {
                return run_sync(
                    ws,
                    &global,
                    new,
                    false,
                    opts.sync_mode(),
                    None,
                    false,
                    true,
                    cli.quiet,
                    cli.json,
                );
            }
            Ok(ok)
        }
        Some(Cmd::Workspace {
            cmd: Some(WsCmd::Rename { old, new }),
        }) => {
            let mut global = global;
            let file = config::resolve(&global, None, Some(&old), &cwd)?.canonicalize()?;
            let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            if stem == config::WS_BASENAME {
                bail!(
                    "{}: a --local workspace is named by its folder; rename the folder",
                    file.display()
                );
            }
            if new.is_empty() || new.contains('/') || new == config::WS_BASENAME {
                bail!("{new:?}: not a workspace name");
            }
            let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("toml");
            let target = file.with_file_name(format!("{new}.{ext}"));
            if target.exists()
                || config::pick_file(&config::workspaces_dir(), &new, Format::Toml).is_some()
            {
                bail!("workspace {new:?} already exists");
            }
            std::fs::rename(&file, &target)
                .with_context(|| format!("rename {} -> {}", file.display(), target.display()))?;
            let (hist_old, hist_new) = (
                file.with_extension("history.json"),
                target.with_extension("history.json"),
            );
            if hist_old.is_file() {
                std::fs::rename(&hist_old, &hist_new)?;
            }
            let (log_old, log_new) = (file.with_extension("log"), target.with_extension("log"));
            if log_old.is_file() {
                std::fs::rename(&log_old, &log_new)?;
            }
            code_sync::log::event(
                Some(&log_new),
                "workspace",
                &format!("renamed {stem} -> {new}"),
            );
            for w in global.workspaces.iter_mut() {
                if config::registry_file(w).as_deref() == Some(file.as_path()) {
                    if let Some(id) = global.ids.remove(&w.to_string_lossy().to_string()) {
                        global.ids.insert(target.to_string_lossy().to_string(), id);
                    }
                    *w = target.clone();
                }
            }
            if global.default_workspace.as_deref() == Some(file.as_path()) {
                global.default_workspace = Some(target.clone());
            }
            config::save_global(&global)?;
            jset("from", &file);
            jset("to", &target);
            say!("workspace {stem} -> {new}");
            say!("config    {}", target.display());
            Ok(ok)
        }
        // bare `-w` in a terminal: pick a workspace (the current one, else the default,
        // preselected) and open its dashboard; `-w -l`, `--json` and pipes list
        Some(Cmd::Workspace { cmd: None }) if tty() && !cli.json => {
            let current = config::resolve_explicit(&global, None, None, &cwd)
                .ok()
                .flatten()
                .or_else(|| config::default_workspace(&global));
            let f = pick_workspace(
                &global,
                "Which workspace? (enter opens its dashboard, esc cancels)",
                current.as_deref(),
            )?;
            *WS_FILE.lock().unwrap() = Some(f.clone());
            tui::run(Workspace::load(&f)?, global, cli.dry)?;
            Ok(ok)
        }
        Some(Cmd::Workspace {
            cmd: None | Some(WsCmd::List { names: false }),
        }) => {
            workspace_list(&global, cli.json)?;
            Ok(ok)
        }
        Some(Cmd::Workspace {
            cmd: Some(WsCmd::Renumber),
        }) => {
            let mut global = global;
            let before = config::registry_ids(&global);
            global.renumber_ids();
            config::save_global(&global)?;
            let after = config::registry_ids(&global);
            for (w, (b, a)) in global.workspaces.iter().zip(before.iter().zip(&after)) {
                if b != a {
                    say!("{} {b} -> {a}", config::registry_name(w));
                    if let Ok(ws) = Workspace::load(w) {
                        ws.log("workspace", &format!("id {b} -> {a}"));
                    }
                }
            }
            workspace_list(&global, cli.json)?;
            Ok(ok)
        }
        Some(Cmd::Workspace {
            cmd: Some(WsCmd::List { names: true }),
        }) => {
            let names: Vec<String> = config::registry_ids(&global)
                .into_iter()
                .chain(global.workspaces.iter().map(|w| config::registry_name(w)))
                .collect();
            jdata(&names);
            for n in names {
                say!("{n}");
            }
            Ok(ok)
        }
        Some(Cmd::Workspace {
            cmd: Some(WsCmd::Default { target, clear }),
        }) => {
            let mut global = global;
            if clear {
                global.default_workspace = None;
            } else if let Some(t) = target {
                let f = config::resolve(&global, None, Some(&t), &cwd)?;
                global.default_workspace = Some(f.canonicalize()?);
            }
            config::save_global(&global)?;
            jset("default", &global.default_workspace);
            match &global.default_workspace {
                Some(d) => {
                    if let Ok(w) = Workspace::load(d) {
                        w.log("workspace", "made the default");
                    }
                    say!("{}", d.display())
                }
                None => say!("(no default workspace)"),
            }
            Ok(ok)
        }
        Some(Cmd::Completions { shell }) => {
            // `csync completions bash` completes `csync`: the script is named after argv[0].
            let bin = std::env::args()
                .next()
                .and_then(|a| {
                    Path::new(&a)
                        .file_name()
                        .map(|f| f.to_string_lossy().to_string())
                })
                .unwrap_or_else(|| "code-sync".into());
            let script = completion_script(shell.clap(), &bin);
            if json_mode() {
                jset("shell", shell.name());
                jset("binary", &bin);
                jset("script", &script);
            } else {
                print!("{script}");
            }
            Ok(ok)
        }
        Some(Cmd::Update { shell }) => {
            let p = config::global_path();
            jset("settings_file", &p);
            if !p.is_file() {
                jset("settings", "none");
                say!(
                    "settings: none ({}); run `code-sync init` first",
                    p.display()
                );
            } else if global.version < config::VERSION {
                let mut g = global.clone();
                g.version = config::VERSION;
                config::save_global(&g)?;
                jset("settings", "upgraded");
                say!("settings: upgraded to version {}", config::VERSION);
            } else {
                jset("settings", "up to date");
                say!("settings: up to date");
            }
            // ponytail: no per-version migration steps yet; serde defaults fill new keys.
            // Add a `match version` here when a key changes meaning.
            for entry in &global.workspaces {
                let Some(file) = config::registry_file(entry) else {
                    continue;
                };
                match Workspace::load(&file) {
                    Ok(mut ws) => {
                        ws.data.version = config::VERSION;
                        ws.save()?;
                        jpush("workspaces", serde_json::json!({"file": file, "ok": true}));
                        say!("workspace {}: ok", file.display());
                    }
                    Err(e) => {
                        jpush(
                            "workspaces",
                            serde_json::json!({"file": file, "ok": false, "error": format!("{e:#}")}),
                        );
                        say!("workspace {}: skipped: {e:#}", file.display())
                    }
                }
            }
            match shell.or_else(Shell::from_env) {
                Some(sh) => {
                    for bin in ["code-sync", "csync"] {
                        let target = completion_target(sh.clap(), bin);
                        if let Some(d) = target.parent() {
                            std::fs::create_dir_all(d)?;
                        }
                        std::fs::write(&target, completion_script(sh.clap(), bin))
                            .with_context(|| format!("write {}", target.display()))?;
                        jpush("completions", &target);
                        say!("completions: {}", target.display());
                    }
                    if sh == Shell::Zsh {
                        say!("  (needs `fpath=(~/.zfunc $fpath)` before `compinit` in ~/.zshrc)");
                    }
                    say!("open a new shell to pick the completions up");
                }
                None => say!(
                    "completions: $SHELL is not bash, zsh or fish; `code-sync update --shell bash|zsh|fish`"
                ),
            }
            Ok(ok)
        }
        Some(Cmd::Config) => {
            let exists = |p: &Path| if p.exists() { "" } else { "   (missing)" };
            let settings = config::global_path();
            let dir = config::workspaces_dir();
            let current = config::resolve(
                &global,
                cli.config.as_deref(),
                cli.workspace.as_deref(),
                &cwd,
            );
            let default = global.default_workspace.clone();
            jset("config_dir", config::global_dir());
            jset("settings", &settings);
            jset("workspaces_dir", &dir);
            jset("workspace", current.as_ref().ok());
            jset(
                "history",
                current
                    .as_ref()
                    .ok()
                    .map(|f| f.with_extension("history.json")),
            );
            let log_file = current
                .as_ref()
                .ok()
                .and_then(|f| Workspace::load(f).ok())
                .and_then(|w| w.log_file());
            jset("log", &log_file);
            jset("default", &default);
            jset("xdg_config_home", std::env::var_os("XDG_CONFIG_HOME"));
            say!("settings    {}{}", settings.display(), exists(&settings));
            say!("workspaces  {}{}", dir.display(), exists(&dir));
            match &current {
                Ok(f) => {
                    say!(
                        "workspace   {}   (current: {})",
                        f.display(),
                        config::registry_name(f)
                    );
                    say!(
                        "history     {}{}",
                        f.with_extension("history.json").display(),
                        exists(&f.with_extension("history.json"))
                    );
                    match &log_file {
                        Some(l) => say!("log         {}{}", l.display(), exists(l)),
                        None => say!("log         off (log = \"\" in the workspace file)"),
                    }
                }
                Err(e) => say!("workspace   none here ({e})"),
            }
            match &default {
                Some(d) => say!("default     {}{}", d.display(), exists(d)),
                None => say!("default     none"),
            }
            if let Some(x) = std::env::var_os("XDG_CONFIG_HOME") {
                say!(
                    "(XDG_CONFIG_HOME={} decides the config dir)",
                    x.to_string_lossy()
                );
            } else {
                say!(
                    "(set XDG_CONFIG_HOME to move the config dir; init --local keeps a workspace file in its folder)"
                );
            }
            Ok(ok)
        }
        Some(Cmd::Log { n, path, set }) => {
            let mut ws = open(&global)?;
            if let Some(p) = set {
                ws.data.opts.log = (p != "default").then_some(p);
                ws.save()?;
                let msg = match ws.log_file() {
                    Some(f) => format!("log file {}", f.display()),
                    None => "log off".into(),
                };
                ws.log("workspace", &msg);
                jset("log", ws.log_file());
                say!("{msg}");
                return Ok(ok);
            }
            let file = ws.log_file();
            jset("file", &file);
            let Some(file) = file else {
                jset("entries", Vec::<String>::new());
                say!(
                    "log off (log = \"\" in {}); `log --set default` turns it on",
                    ws.file.display()
                );
                return Ok(ok);
            };
            let entries = code_sync::log::tail(&file, n);
            jset("entries", &entries);
            if path {
                say!("{}", file.display());
            } else {
                say!(
                    "log {}{}",
                    file.display(),
                    if file.is_file() {
                        ""
                    } else {
                        "   (nothing logged yet)"
                    }
                );
                for e in entries {
                    say!("{e}");
                }
            }
            Ok(ok)
        }
        Some(Cmd::Faq { words }) => {
            let rows = code_sync::faq::find(&words);
            if cli.json {
                jdata(&rows);
            } else if rows.is_empty() {
                say!(
                    "No question matches {:?}. `code-sync faq` lists them all.",
                    words.join(" ")
                );
            } else {
                let qw = rows.iter().map(|r| r.question.len()).max().unwrap_or(0);
                let mut section = "";
                for r in &rows {
                    if r.section != section {
                        if !section.is_empty() {
                            say!();
                        }
                        section = &r.section;
                        say!("{section}");
                    }
                    say!("{:<5} {:<qw$}  {}", r.number, r.question, r.answer);
                }
                say!();
                say!(
                    "`code-sync <command> --help` explains the options; docs/FAQ.md links further."
                );
            }
            Ok(ok)
        }
        Some(Cmd::History { n }) => {
            let ws = open(&global)?;
            let runs = history::read(&ws.history_file());
            if cli.json {
                jdata(&runs[..runs.len().min(n)]);
            } else {
                say!(
                    "{:<20} {:>8} {:>5} {:>7} {:>6} {:>7} {:>6}",
                    "started",
                    "ms",
                    "total",
                    "updated",
                    "failed",
                    "skipped",
                    "cloned"
                );
                for r in runs.iter().take(n) {
                    say!(
                        "{:<20} {:>8} {:>5} {:>7} {:>6} {:>7} {:>6}",
                        r.started_at,
                        r.duration_ms,
                        r.total,
                        r.updated,
                        r.failed,
                        r.skipped,
                        r.cloned
                    );
                }
            }
            Ok(ok)
        }
    }
}

fn tty() -> bool {
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

/// `[alpha] [beta]`: names as the questions show them.
fn bracketed(names: &[String]) -> String {
    names
        .iter()
        .map(|n| format!("[{n}]"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// inquire draws `? ` before a question; here it is `> `, before and after the answer (an empty
/// prefix would leave the separating space as a stray indent). Idempotent, called before each
/// prompt.
fn plain_prompts() {
    use inquire::ui::{RenderConfig, Styled};
    inquire::set_global_render_config(
        RenderConfig::default_colored()
            .with_prompt_prefix(Styled::new(">"))
            .with_answered_prompt_prefix(Styled::new(">")),
    );
}

/// A prompt's result, or the way out: ctrl-c ends the run (exit 130, a line that says so, the
/// terminal left clean), esc or a closed terminal gives `fallback`.
fn answered<T>(r: Result<T, inquire::InquireError>, fallback: T) -> T {
    match r {
        Ok(v) => v,
        Err(inquire::InquireError::OperationInterrupted) => {
            eprintln!("\ncode-sync: interrupted, nothing changed");
            std::process::exit(130)
        }
        Err(_) => fallback,
    }
}

/// Which registered workspace when `cwd` is in none of them: the only one, else the picker
/// (default preselected, `enter` picks, `esc` cancels); `silent` (`--json`, `-Q`) and pipes
/// take the default as before.
fn choose_workspace(global: &Global, silent: bool) -> Result<PathBuf> {
    let files = registered_files(global);
    let default = config::default_workspace(global);
    if files.len() <= 1 || silent || !tty() {
        return default
            .or_else(|| files.first().cloned())
            .ok_or_else(config::no_workspace);
    }
    pick_workspace(
        global,
        "Which workspace? (not inside one; enter picks, esc cancels)",
        default.as_deref(),
    )
}

/// The first registered workspace whose file has one of `urls`: a repo with that URL, or a
/// group listing that owner. `info <URL>` outside every tree uses it as context.
fn workspace_holding(global: &Global, urls: &[String]) -> Option<PathBuf> {
    let targets: Vec<github::Target> = urls
        .iter()
        .filter_map(|u| github::parse_url(u).ok())
        .collect();
    registered_files(global).into_iter().find(|f| {
        let Ok(ws) = Workspace::load(f) else {
            return false;
        };
        targets.iter().any(|t| {
            let url = t.https_url();
            match &t.repo {
                Some(_) => ws.repos().any(|r| r.url.eq_ignore_ascii_case(&url)),
                None => ws
                    .data
                    .groups
                    .iter()
                    .any(|g| g.url.eq_ignore_ascii_case(&url)),
            }
        })
    })
}

/// Registered workspace files that exist, registry order.
fn registered_files(global: &Global) -> Vec<PathBuf> {
    global
        .workspaces
        .iter()
        .filter_map(|w| config::registry_file(w))
        .filter(|f| f.is_file())
        .collect()
}

/// The picker over the registered workspaces: `name  root  (default)`, cursor on `at` (else
/// the first), `enter` picks, `esc` cancels. Needs a terminal.
fn pick_workspace(global: &Global, msg: &str, at: Option<&Path>) -> Result<PathBuf> {
    let files = registered_files(global);
    if files.is_empty() {
        return Err(config::no_workspace());
    }
    let default = config::default_workspace(global);
    let labels: Vec<String> = files
        .iter()
        .map(|f| {
            let root = Workspace::load(f)
                .map(|w| w.root().display().to_string())
                .unwrap_or_default();
            format!(
                "{:<20} {root}{}",
                config::registry_name(f),
                if default.as_ref() == Some(f) {
                    "  (default)"
                } else {
                    ""
                }
            )
        })
        .collect();
    let at = at
        .and_then(|d| files.iter().position(|f| f == d))
        .unwrap_or(0);
    plain_prompts();
    let picked = inquire::Select::new(msg, labels.clone())
        .with_starting_cursor(at)
        .prompt();
    let l = match picked {
        Err(inquire::InquireError::OperationCanceled) => bail!("cancelled, nothing changed"),
        r => answered(r, labels[at].clone()),
    };
    let i = labels.iter().position(|x| *x == l).unwrap_or(at);
    Ok(files[i].clone())
}

fn confirm(msg: &str, default: bool) -> bool {
    if !tty() {
        return default;
    }
    plain_prompts();
    println!(); // the question stands apart from the plan above it
    answered(
        inquire::Confirm::new(msg).with_default(default).prompt(),
        false,
    )
}

/// Multi-select over repo names; returns the chosen names. Non-tty: `preselected` as is.
/// Esc is an error, not an empty pick: the callers save after the picker, and "picked nothing"
/// would write the new repos as unchecked, so the next run finds nothing new to offer.
fn pick(msg: &str, rows: Vec<(String, String)>, preselected: &[String]) -> Result<Vec<String>> {
    if !tty() || rows.is_empty() {
        return Ok(preselected.to_vec());
    }
    let defaults: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, (n, _))| preselected.contains(n))
        .map(|(i, _)| i)
        .collect();
    let labels: Vec<String> = rows.iter().map(|(_, l)| l.clone()).collect();
    plain_prompts();
    let picked = inquire::MultiSelect::new(msg, labels.clone())
        .with_default(&defaults)
        .with_page_size(30)
        .prompt();
    let picked = match picked {
        Err(inquire::InquireError::OperationCanceled) => bail!("cancelled, nothing changed"),
        r => answered(r, vec![]),
    };
    Ok(rows
        .into_iter()
        .filter(|(_, l)| picked.contains(l))
        .map(|(n, _)| n)
        .collect())
}

/// One `remove` plan / picker row: `#no  name  group  nickname  url`.
fn remove_row(p: &sync::RemovePlanned) -> String {
    format!(
        "#{:<4} {:<36} {:<12} {:<12} {}",
        p.no,
        p.name,
        p.group.as_deref().unwrap_or("-"),
        p.nickname.as_deref().unwrap_or("-"),
        p.url
    )
}

/// The day of a listed repo's last push (`pushed_at` from GitHub), `-` when it gave none.
fn pushed_day(r: &Repo) -> &str {
    r.pushed_at
        .as_deref()
        .map(|d| &d[..d.len().min(10)])
        .unwrap_or("-")
}

/// One picker / listing row for a repo the owner lists: name, kind (`fork`, `archived`), day
/// of the last push, description. A name alone says nothing about whether the repo is alive.
fn listed_row(r: &Repo) -> String {
    format!(
        "{:<40} {:<13} {:<10} {}",
        r.name,
        r.kind_label(),
        pushed_day(r),
        r.description.short
    )
}

fn ask_dirty(name: &str) -> OnDirty {
    if !tty() {
        return OnDirty::Fetch;
    }
    let labels: Vec<&str> = OnDirty::ALL.iter().map(|o| o.label()).collect();
    plain_prompts();
    let _terminal = PROMPT.lock().unwrap_or_else(|p| p.into_inner());
    let picked = inquire::Select::new(
        &format!("{name} has local changes. How to sync it (stored per repo)?"),
        labels.clone(),
    )
    .prompt();
    let l = answered(picked, labels[0]);
    OnDirty::ALL[labels.iter().position(|x| *x == l).unwrap_or(0)]
}

/// A local path (clone or folder of clones) or a GitHub URL (repo or owner).
fn add_target(
    ws: &mut Workspace,
    target: &str,
    opts: &config::Opts,
    filters: config::Filters,
    depth: usize,
    cwd: &Path,
) -> Result<Vec<String>> {
    let p = cwd.join(target);
    if p.is_dir() {
        init_dir(ws, &p, depth)
    } else {
        init_url(ws, target, opts, filters).with_context(|| format!("{target:?}: not a directory"))
    }
}

fn report_count(ws: &Workspace, new: usize) {
    say!(
        "{}: {} repos ({} new)",
        ws.file.display(),
        ws.repo_count(),
        new
    );
}

/// Clone whatever is missing (asks unless `yes`).
fn offer_clone(
    ws: Workspace,
    global: &Global,
    yes: bool,
    quiet: bool,
    json: bool,
) -> Result<std::process::ExitCode> {
    let to_clone: Vec<&Repo> = ws
        .repos()
        .filter(|r| r.sync && !git::is_repo(&ws.repo_dir(r)))
        .collect();
    if to_clone.is_empty()
        || !(yes || confirm(&format!("Clone {} repos now?", to_clone.len()), true))
    {
        return Ok(std::process::ExitCode::SUCCESS);
    }
    let names: Vec<String> = to_clone.iter().map(|r| r.path.clone()).collect();
    let mode = ws.opts(global).sync_mode();
    run_sync(
        ws, global, names, false, mode, None, false, true, quiet, json,
    )
}

fn init_url(
    ws: &mut Workspace,
    url: &str,
    opts: &config::Opts,
    filters: config::Filters,
) -> Result<Vec<String>> {
    let t = github::parse_url(url)?;
    if let Some(repo) = &t.repo {
        if ws
            .group_mut(&t.https_url(), Kind::Single)
            .repos
            .iter()
            .any(|r| r.name == *repo)
        {
            return Ok(vec![]);
        }
        // the metadata a listing would give (fork, archived, description, last push), so the
        // repo lands in forks/ or archived/ and `remove --forks` finds it
        let mut r = Repo::new(repo, &t.https_url(), "");
        github::fetch_meta(&mut r, github::token().as_deref());
        r.path = github::repo_path(
            opts.structure(),
            &t.host,
            &t.owner,
            repo,
            r.archived,
            r.fork,
        );
        r.ssh_url = t.ssh_url();
        if url.starts_with("git@") || url.starts_with("ssh://") {
            r.auth = Some(Auth::Ssh);
        }
        ws.group_mut(&t.https_url(), Kind::Single).repos.push(r);
        return Ok(vec![repo.clone()]);
    }
    if !t.is_github() {
        bail!(
            "only github.com owners can be listed; give a repository URL for {}",
            t.host
        );
    }
    let token = github::token();
    let (repos, is_org) = github::list_owner(&t.owner, token.as_deref(), filters)?;
    let kind = if is_org {
        Kind::GithubOrg
    } else {
        Kind::GithubUser
    };
    let structure = opts.structure().to_string();
    let url = t.https_url();
    let g = ws.group_mut(&url, kind);
    g.filters = Some(filters);
    let new = github::merge_listing(g, &repos, &structure, true);
    ws.absorb_duplicates(&url);
    Ok(new)
}

fn init_mine(
    ws: &mut Workspace,
    opts: &config::Opts,
    filters: config::Filters,
    yes: bool,
) -> Result<Vec<String>> {
    let token =
        github::token().with_context(|| format!("--mine needs a token; {}", github::TOKEN_HINT))?;
    let (me, orgs) = github::mine(&token)?;
    let chosen = if yes || orgs.is_empty() {
        orgs.clone()
    } else {
        pick(
            "Which orgs to include?",
            orgs.iter().map(|o| (o.clone(), o.clone())).collect(),
            &orgs,
        )?
    };
    let structure = opts.structure().to_string();
    let mut new = vec![];
    let own = github::list_mine(&token, filters)?;
    let g = ws.group_mut(&format!("https://github.com/{me}"), Kind::GithubMine);
    g.filters = Some(filters);
    new.extend(github::merge_listing(g, &own, &structure, true));
    for o in chosen {
        let (repos, _) = github::list_owner(&o, Some(&token), filters)?;
        let g = ws.group_mut(&format!("https://github.com/{o}"), Kind::GithubOrg);
        g.filters = Some(filters);
        new.extend(github::merge_listing(g, &repos, &structure, true));
    }
    if !yes && !new.is_empty() {
        let rows = ws
            .repos()
            .filter(|r| new.contains(&r.name))
            .map(|r| (r.name.clone(), listed_row(r)))
            .collect();
        let keep = pick(
            "Which repos to sync (name, last push, description)?",
            rows,
            &new,
        )?;
        for r in ws.repos_mut() {
            if new.contains(&r.name) {
                r.sync = keep.contains(&r.name);
            }
        }
    }
    Ok(new)
}

fn init_dir(ws: &mut Workspace, dir: &Path, depth: usize) -> Result<Vec<String>> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut ents: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        ents.sort();
        for p in ents {
            if git::is_repo(&p) {
                out.push(p);
            } else if depth > 1 {
                walk(&p, depth - 1, out);
            }
        }
    }
    let mut found = vec![];
    let root = ws.root().canonicalize().unwrap_or(ws.root());
    let mut dir_abs = dir.canonicalize().unwrap_or(dir.to_path_buf());
    if git::is_repo(&dir_abs) {
        // `--dir <repo>`: import that one clone; group by its parent folder
        found.push(dir_abs.clone());
        dir_abs = dir_abs.parent().map(Path::to_path_buf).unwrap_or(dir_abs);
    } else {
        walk(dir, depth.max(1), &mut found);
    }
    let group_url = dir_abs.to_string_lossy().to_string();
    let mut new = vec![];
    for p in found {
        let Some(url) = git::remote_url(&p) else {
            eprintln!("warning: {}: no origin remote, skipped", p.display());
            continue;
        };
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        let rel = p
            .strip_prefix(&root)
            .map(|r| r.to_string_lossy().to_string())
            .unwrap_or(p.to_string_lossy().to_string());
        if ws.repos().any(|r| r.path == rel) {
            continue; // already tracked, in this folder group or any other
        }
        let st = git::status(&p).unwrap_or_default();
        let g = ws.group_mut(&group_url, Kind::Dir);
        let mut r = Repo::new(&name, &url, &rel);
        if let Ok(t) = github::parse_url(&url) {
            r.url = t.https_url();
            r.ssh_url = t.ssh_url();
            if url.starts_with("git@") || url.starts_with("ssh://") {
                r.auth = Some(Auth::Ssh);
            }
        }
        r.update_hash = git::head(&p).ok();
        r.committed_at = git::last_commit(&p).map(|c| c.date);
        r.updated_at = Some(code_sync::now());
        r.state = if st.dirty() {
            State::Dirty
        } else {
            State::UpToDate
        };
        new.push(name);
        g.repos.push(r);
    }
    Ok(new)
}

/// Re-list every GitHub group. New repos: `sync=false` + picker (or `--yes`: `sync=true`).
/// `removed`: names on a group's `removed` list are listed again as new and go through the
/// picker; the ones not picked are dropped again and stay on the list.
fn do_refresh(
    ws: &mut Workspace,
    opts: &config::Opts,
    yes: bool,
    removed: bool,
) -> Result<Vec<String>> {
    let token = github::token();
    let structure = opts.structure().to_string();
    let mut new = vec![];
    let mut offered: Vec<(usize, String)> = vec![];
    for gi in 0..ws.data.groups.len() {
        let g = &ws.data.groups[gi];
        if !g.kind.is_listed() {
            // single GitHub repos: their metadata is re-read, nothing is added or removed
            for r in ws.data.groups[gi].repos.iter_mut() {
                github::fetch_meta(r, token.as_deref());
            }
            continue;
        }
        let t = github::parse_url(&g.url)?;
        let filters = g.filters.unwrap_or(opts.filters());
        // the whole listing; the filters are applied below, with two exceptions
        let all = config::Filters {
            include_archived: true,
            include_forks: true,
        };
        let listing = match g.kind {
            Kind::GithubMine => {
                github::list_mine(token.as_deref().with_context(|| github::TOKEN_HINT)?, all)?
            }
            _ => github::list_owner(&t.owner, token.as_deref(), all)?.0,
        };
        let hidden = if removed {
            std::mem::take(&mut ws.data.groups[gi].removed)
        } else {
            vec![]
        };
        let repos = github::for_listing(listing, filters, &hidden, &ws.data.groups[gi]);
        let added = github::merge_listing(&mut ws.data.groups[gi], &repos, &structure, yes);
        let g = &mut ws.data.groups[gi];
        for n in hidden {
            if added.contains(&n) {
                offered.push((gi, n));
            } else {
                g.removed.push(n); // no longer listed at the owner: keep it remembered
            }
        }
        new.extend(added);
    }
    if !yes && !new.is_empty() {
        let rows = ws
            .repos()
            .filter(|r| new.contains(&r.name))
            .map(|r| (r.name.clone(), listed_row(r)))
            .collect();
        let keep = pick(
            "New repos found (name, kind, last push, description). Which to sync?",
            rows,
            &[],
        )?;
        for r in ws.repos_mut() {
            if keep.contains(&r.name) {
                r.sync = true;
            }
        }
        for (gi, n) in offered {
            if !keep.contains(&n) {
                let g = &mut ws.data.groups[gi];
                g.repos.retain(|r| r.name != n);
                g.removed.push(n.clone());
                new.retain(|x| x != &n);
            }
        }
    }
    Ok(new)
}

/// Print `SyncEvent`s one line per repo; returns the number of failed repos.
fn print_events(rx: mpsc::Receiver<sync::SyncEvent>, quiet: bool, json: bool) -> usize {
    let mut failed = 0;
    for ev in rx {
        match ev {
            sync::SyncEvent::Done {
                name,
                state,
                hash,
                msg,
                ..
            } => {
                if state == State::Error {
                    failed += 1;
                }
                if json {
                    jpush(
                        "repos",
                        serde_json::json!({"name": name, "state": state.name(), "hash": hash, "message": msg}),
                    );
                } else if !quiet || state == State::Error {
                    let _terminal = PROMPT.lock().unwrap_or_else(|p| p.into_inner());
                    say!(
                        "{:<40} {:<12} {:<8} {}",
                        name,
                        state.name(),
                        hash.as_deref().map(|h| &h[..h.len().min(8)]).unwrap_or("-"),
                        msg
                    );
                }
            }
            sync::SyncEvent::Finished(r) if json => jset("summary", &r),
            sync::SyncEvent::Finished(r) if !quiet => {
                say!(
                    "{} repos: {} updated, {} cloned, {} skipped, {} failed, {} ms",
                    r.total,
                    r.updated,
                    r.cloned,
                    r.skipped,
                    r.failed,
                    r.duration_ms
                );
            }
            _ => {}
        }
    }
    failed
}

#[allow(clippy::too_many_arguments)]
fn run_sync(
    ws: Workspace,
    global: &Global,
    names: Vec<String>,
    all: bool,
    mode: SyncMode,
    concurrency: Option<usize>,
    dry_run: bool,
    yes: bool,
    quiet: bool,
    json: bool,
) -> Result<std::process::ExitCode> {
    let mut opts = ws.opts(global);
    if let Some(c) = concurrency {
        opts.concurrency = Some(c);
    }
    ws.resolve_repos(&names)?;
    let selected = sync::select(&ws, &names, all);
    let plan = sync::plan(&ws, &selected, mode);
    jset(
        "plan",
        plan.iter()
            .map(|p| serde_json::json!({"action": p.action.name(), "name": p.name, "path": p.path, "reason": p.reason}))
            .collect::<Vec<_>>(),
    );
    if dry_run {
        for p in &plan {
            say!("{:<6} {:<40} {}", p.action.name(), p.name, p.reason);
        }
        return Ok(std::process::ExitCode::SUCCESS);
    }
    let ro = sync::RunOpts::from_opts(&opts, mode);
    let (tx, rx) = mpsc::channel();
    let ws = Mutex::new(ws);
    let ask: &(dyn Fn(&str) -> OnDirty + Sync) = if yes { &|_| OnDirty::Fetch } else { &ask_dirty };
    let printer = std::thread::spawn(move || print_events(rx, quiet, json));
    sync::run(&ws, plan, &ro, &tx, ask)?;
    drop(tx);
    let failed = printer.join().unwrap_or(0);
    Ok(if failed > 0 {
        std::process::ExitCode::from(1)
    } else {
        std::process::ExitCode::SUCCESS
    })
}

#[allow(clippy::too_many_arguments)]
/// What a word on `info` means: repos of the workspace (by path) and, for a URL that is not
/// in the file, the GitHub repo itself.
/// Repo paths in the workspace, GitHub repos outside it, and GitHub owners (a URL without a
/// repo: `https://github.com/example-corp`, `example-corp/`).
type InfoTargets = (Vec<String>, Vec<github::Target>, Vec<github::Target>);

fn info_targets(ws: Option<&Workspace>, words: &[String]) -> Result<InfoTargets> {
    let rows = ws
        .map(|ws| list_rows(ws, &[], Order::Group, false, &[]))
        .unwrap_or_default();
    let mut paths = vec![];
    let mut remote = vec![];
    let mut owners = vec![];
    for w in words {
        if let Some(ws) = ws {
            if let Ok(n) = w.parse::<usize>() {
                match n.checked_sub(1).and_then(|i| rows.get(i)) {
                    Some(r) => paths.push(r.path.clone()),
                    None => bail!("no repo number {n}: `list` has {} rows", rows.len()),
                }
                continue;
            }
            if let Ok(keys) = ws.resolve_repos(std::slice::from_ref(w)) {
                paths.extend(keys);
                continue;
            }
            // the URL as the file has it (a local path remote too), then anything `parse_url` reads
            if let Some(r) = ws.repos().find(|r| r.url.eq_ignore_ascii_case(w)) {
                paths.push(r.path.clone());
                continue;
            }
        }
        let t = github::parse_url(w).with_context(|| format!("unknown repo or group {w:?}"))?;
        if t.repo.is_none() {
            if !t.github_api() {
                bail!("{w}: only GitHub owners can be looked up");
            }
            owners.push(t);
            continue;
        }
        let url = t.https_url();
        match ws.and_then(|ws| ws.repos().find(|r| r.url.eq_ignore_ascii_case(&url))) {
            Some(r) => paths.push(r.path.clone()),
            None if t.is_github() => remote.push(t),
            None => bail!("{w}: not in the workspace, and only GitHub repos can be looked up"),
        }
    }
    paths.dedup();
    Ok((paths, remote, owners))
}

fn say_rows(rows: Vec<info::Row>) {
    for line in info::text(rows) {
        say!("{line}");
    }
}

/// `info`: one block per repo. Workspace repos get their entry, live `git status`, clone
/// facts and (unless `--local`) GitHub counts; a URL outside the workspace gets GitHub only.
/// No workspace (URLs only, none has them): the settings' defaults, `no workspace` in the header.
fn info(
    ws: Option<&Workspace>,
    global: &Global,
    words: &[String],
    fetch: bool,
    local: bool,
) -> Result<()> {
    let (paths, remote, owners) = info_targets(ws, words)?;
    let opts = ws
        .map(|ws| ws.opts(global))
        .unwrap_or_else(|| global.defaults.clone().over(&config::Opts::builtin()));
    let rows = ws
        .map(|ws| list_rows(ws, &[], Order::Group, false, &[]))
        .unwrap_or_default();
    let ws_name = ws.map(|ws| config::registry_name(&ws.file));
    let token = (!local).then(github::token).flatten();
    let gh = |url: &str, days: u32| -> Option<Result<github::RepoInfo>> {
        if local {
            return None;
        }
        // `github.com-work` style SSH host aliases are GitHub too
        let t = github::parse_url(url).ok().filter(Target::github_api)?;
        let name = t.repo.clone()?;
        Some(
            github::repo(&t.owner, &name, token.as_deref()).map(|mut g| {
                github::repo_counts(&mut g, &t.owner, days, token.as_deref());
                g
            }),
        )
    };
    let mut first = true;
    for p in &paths {
        let ws = ws.expect("a path comes from a workspace");
        let r = ws.repos().find(|r| &r.path == p).expect("resolved above");
        let no = rows
            .iter()
            .position(|x| x.path == *p)
            .map(|i| i + 1)
            .unwrap_or(0);
        let dir = ws.repo_dir(r);
        let cloned = git::is_repo(&dir);
        let act = r.activity.unwrap_or(opts.activity());
        let st = if cloned {
            if fetch {
                let _ = git::fetch(&dir);
            }
            git::status(&dir).ok()
        } else {
            None
        };
        let facts = cloned.then(|| info::local(&dir, act));
        let github = gh(&r.url, act.active_days);
        let last_push = r
            .pushed_at
            .clone()
            .or_else(|| facts.as_ref().and_then(|f| f.last_date.clone()));
        if json_mode() {
            jpush(
                "repos",
                serde_json::json!({
                    "workspace": config::registry_name(&ws.file), "no": no, "group": r.group,
                    "name": r.name, "nickname": r.nickname, "url": r.url, "ssh_url": r.ssh_url,
                    "path": r.path, "dir": dir, "cloned": cloned, "sync": r.sync,
                    "auth": r.auth.map(|a| format!("{a:?}").to_lowercase()), "on_dirty": r.on_dirty.map(|o| o.name()),
                    "state": sync::live_state(r.state, st.as_ref()).name(), "git": st,
                    "last_synced": r.updated_at, "hash": r.update_hash, "pushed_at": r.pushed_at,
                    "default_branch": r.default_branch, "archived": r.archived, "fork": r.fork,
                    "submodules": r.submodules, "description": r.description.short, "error": r.error,
                    "local": facts, "activity": info::verdict(r.archived, last_push.as_deref(), act),
                    "activity_days": act,
                    "github": github.as_ref().and_then(|g| g.as_ref().ok()),
                    "github_error": github.as_ref().and_then(|g| g.as_ref().err().map(|e| e.to_string())),
                }),
            );
            continue;
        }
        if !first {
            say!();
        }
        first = false;
        let github_text = github
            .as_ref()
            .map(|g| g.as_ref().cloned().map_err(|e| e.to_string()));
        let e = info::Entry {
            r,
            no,
            workspace: &config::registry_name(&ws.file),
            dir: &dir,
            cloned,
            status: st.as_ref(),
            facts: facts.as_ref(),
            github: github_text.as_ref(),
            github_loading: false,
            act,
        };
        say!("{}", e.header());
        say_rows(e.rows());
    }
    for t in &remote {
        let name = t.repo.clone().unwrap_or_default();
        let act = opts.activity();
        let g = github::repo(&t.owner, &name, token.as_deref()).map(|mut g| {
            github::repo_counts(&mut g, &t.owner, act.active_days, token.as_deref());
            g
        })?;
        if json_mode() {
            jpush(
                "repos",
                serde_json::json!({
                    "workspace": serde_json::Value::Null, "name": g.name, "url": g.html_url,
                    "description": g.description, "default_branch": g.default_branch,
                    "archived": g.archived, "fork": g.fork, "github": g,
                    "activity": info::verdict(g.archived, g.pushed_at.as_deref(), act), "activity_days": act,
                }),
            );
            continue;
        }
        if !first {
            say!();
        }
        first = false;
        // the same rows and numbers as a workspace repo, minus what only a clone or an
        // entry has (state, commits, structure, settings)
        let mut r = Repo::new(&g.name, &g.html_url, "");
        r.description.short = g.description.clone().unwrap_or_default();
        r.default_branch = g.default_branch.clone();
        r.pushed_at = g.pushed_at.clone();
        (r.archived, r.fork) = (g.archived, g.fork);
        say!(
            "{}  {}{}",
            g.name,
            match &ws_name {
                Some(n) => format!("not in workspace {n}"),
                None => "no workspace".into(),
            },
            if g.fork { "  (fork)" } else { "" }
        );
        let g = Ok(g);
        let e = info::Entry {
            r: &r,
            no: 0,
            workspace: "",
            dir: Path::new(""),
            cloned: false,
            status: None,
            facts: None,
            github: Some(&g),
            github_loading: false,
            act,
        };
        say_rows(info::only(e.rows(), &["repo", "activity", "github"]));
    }
    for t in &owners {
        if local {
            bail!(
                "{}: an owner has nothing local; drop --local",
                t.https_url()
            );
        }
        if github::offline() {
            bail!("{}: offline (CODE_SYNC_OFFLINE is set)", t.https_url());
        }
        let url = t.https_url();
        let act = opts.activity();
        let group = ws.and_then(|ws| {
            ws.data
                .groups
                .iter()
                .find(|g| g.url.eq_ignore_ascii_case(&url))
        });
        let o = github::owner(&t.owner, token.as_deref())?;
        if json_mode() {
            let forks = o.repos.iter().filter(|a| a.fork).count();
            let archived = o.repos.iter().filter(|a| a.archived).count();
            jpush(
                "owners",
                serde_json::json!({
                    "url": url, "login": o.login, "kind": o.kind.to_lowercase(), "name": o.name,
                    "created_at": o.created_at, "followers": o.followers, "following": o.following,
                    "public_repos": o.public_repos, "company": o.company, "location": o.location, "blog": o.blog,
                    "listed": o.repos.len(), "forks": forks, "archived": archived,
                    "sources": o.repos.iter().filter(|a| !a.fork && !a.archived).count(),
                    "last_push": o.repos.iter().filter_map(|a| a.pushed_at.as_deref()).max(),
                    "activity_days": act,
                    "workspace": group.map(|g| serde_json::json!({
                        "name": ws_name, "kind": g.kind.name(),
                        "recorded": g.repos.len(), "sync_on": g.repos.iter().filter(|r| r.sync).count(),
                        "hidden": g.removed.len(), "listed_at": g.listed_at,
                    })),
                }),
            );
            continue;
        }
        if !first {
            say!();
        }
        first = false;
        say!(
            "{}  {}  {}",
            o.login,
            o.kind.to_lowercase(),
            match (group, &ws_name) {
                (Some(_), Some(n)) => format!("workspace {n}"),
                (None, Some(n)) => format!("not in workspace {n}"),
                _ => "no workspace".into(),
            }
        );
        let o = Ok(o);
        say_rows(info::owner_rows(
            &url,
            Some(&o),
            false,
            group,
            act,
            ws_name.as_deref().unwrap_or_default(),
        ));
    }
    Ok(())
}

fn status(
    ws: &Workspace,
    names: &[String],
    fetch: bool,
    uncommitted: bool,
    behind: bool,
    full: bool,
    json: bool,
) -> Result<()> {
    let keys = ws.resolve_repos(names)?;
    let mut rows = vec![];
    for r in ws.repos() {
        if !names.is_empty() && !keys.contains(&r.path) {
            continue;
        }
        let dir = ws.repo_dir(r);
        let st = if git::is_repo(&dir) {
            if fetch {
                let _ = git::fetch(&dir);
            }
            git::status(&dir).ok()
        } else {
            None
        };
        if uncommitted && !st.as_ref().is_some_and(|s| s.dirty()) {
            continue;
        }
        if behind && !st.as_ref().is_some_and(|s| s.behind > 0) {
            continue;
        }
        rows.push((r, st));
    }
    if json {
        let v: Vec<serde_json::Value> = rows
            .iter()
            .map(|(r, st)| serde_json::json!({"name": r.name, "sync": r.sync, "state": sync::live_state(r.state, st.as_ref()).name(), "dirty": st.as_ref().map(|s| s.dirty()), "stored_state": r.state.name(), "stored_dirty": r.dirty, "hash": r.update_hash, "updated_at": r.updated_at, "on_dirty": r.on_dirty.map(|o| o.name()), "submodules": r.submodules, "path": r.path, "git": st}))
            .collect();
        jdata(v);
        return Ok(());
    }
    say!(
        "{:<4} {:<36} {:<16} {:<12} {:<5} {:<11} {:<12} {:<20} {:<8}{}",
        "sync",
        "name",
        "branch",
        "state",
        "tree",
        "commits +/-",
        "files",
        "updated_at",
        "hash",
        if full { " description" } else { "" }
    );
    let mut any_changes = false;
    for (r, st) in &rows {
        let (branch, ahead, behind, changes, tree) = match &st {
            Some(s) => (
                s.branch.clone(),
                s.ahead,
                s.behind,
                s.dirty_label(),
                if s.dirty() { "dirty" } else { "clean" },
            ),
            None => ("-".into(), 0, 0, "-".into(), "-"),
        };
        say!(
            "{:<4} {:<36} {:<16} {:<12} {:<5} {:>7}/{:<3} {:<12} {:<20} {:<8}{}",
            if r.sync { "[x]" } else { "[ ]" },
            r.name,
            branch,
            sync::live_state(r.state, st.as_ref()).name(),
            tree,
            ahead,
            behind,
            changes,
            r.updated_at.as_deref().unwrap_or("-"),
            r.hash8(),
            if full {
                format!(" {}", r.description.short)
            } else {
                String::new()
            }
        );
        any_changes |= st.as_ref().is_some_and(|s| s.dirty());
    }
    if any_changes {
        say!();
        say!("files: +staged ~unstaged ?untracked; commits +/-: ahead/behind upstream");
    }
    Ok(())
}

fn workspace_list(global: &Global, json: bool) -> Result<()> {
    let rows: Vec<(PathBuf, Option<Workspace>)> = global
        .workspaces
        .iter()
        .map(|w| {
            (
                w.clone(),
                config::registry_file(w).and_then(|f| Workspace::load(&f).ok()),
            )
        })
        .collect();
    let ids = config::registry_ids(global);
    // `*` the default, `>` the one a command here would use (cwd inside its root, or the default)
    let cwd = std::env::current_dir().unwrap_or_default();
    let current = config::resolve(global, None, None, &cwd)
        .ok()
        .and_then(|f| f.canonicalize().ok());
    let is_current =
        |p: &Path| config::registry_file(p).and_then(|f| f.canonicalize().ok()) == current;
    if json {
        let v: Vec<serde_json::Value> = rows
            .iter()
            .zip(&ids)
            .map(|((p, ws), id)| serde_json::json!({"id": id, "name": config::registry_name(p), "file": p, "root": ws.as_ref().map(|w| w.root()), "default": global.default_workspace.as_ref() == Some(p), "current": is_current(p), "repos": ws.as_ref().map(|w| w.repo_count()), "last_synced": ws.as_ref().and_then(|w| w.data.last_synced.clone())}))
            .collect();
        jdata(v);
        return Ok(());
    }
    if rows.is_empty() {
        say!("no registered workspaces (run `code-sync init` in a folder)");
    }
    for ((p, ws), id) in rows.into_iter().zip(ids) {
        let mark = format!(
            "{}{}",
            if global.default_workspace.as_ref() == Some(&p) {
                "*"
            } else {
                " "
            },
            if is_current(&p) { ">" } else { " " }
        );
        let name = config::registry_name(&p);
        match ws {
            Some(w) => say!(
                "{mark} {id:<4} {name:<20} {:<40} {:>4} repos  last sync {}",
                w.root().display(),
                w.repo_count(),
                w.data.last_synced.as_deref().unwrap_or("never")
            ),
            None => say!(
                "{mark} {id:<4} {name:<20} {:<40} (file missing)",
                p.display()
            ),
        }
    }
    Ok(())
}

/// Completion script for `bin` (`code-sync` or `csync`) in `shell`.
/// ponytail: static scripts, so repo and workspace names are not completed;
/// clap_complete's dynamic mode if that is ever missed.
fn completion_script(shell: clap_complete::Shell, bin: &str) -> String {
    let mut buf = Vec::new();
    clap_complete::generate(shell, &mut Cli::command(), bin.to_string(), &mut buf);
    let mut script = String::from_utf8(buf).expect("clap_complete writes UTF-8");
    if bin.contains('-') {
        // clap_complete 4.6 (bash) writes the detected command as `code__sync__subcmd__init`
        // but labels its case as `code__subcmd__sync__subcmd__init`: no options after a
        // subcommand. Make the labels match the detection.
        script = script.replace(&bin.replace('-', "__subcmd__"), &bin.replace('-', "__"));
    }
    // Workspace names and ids come from the binary at completion time (`workspace list
    // --names`); the static script offered files for `-w`, `--into-workspace` and the
    // `workspace default|rename` positionals. The flag forms of the commands (`-s`) and of
    // the workspace subcommands (`-w -l`) are added to the bash word lists.
    let names = format!("$({bin} workspace list --names 2>/dev/null)");
    if shell == clap_complete::Shell::Bash {
        let f = bin.replace('-', "__");
        let files = "COMPREPLY=($(compgen -f \"${cur}\"))";
        let words =
            |extra: &str| format!("COMPREPLY=($(compgen -W \"{names}{extra}\" -- \"${{cur}}\"))");
        for opt in ["--workspace", "-w", "--into-workspace"] {
            script = script.replace(
                &format!("{opt})\n                    {files}"),
                &format!("{opt})\n                    {}", words("")),
            );
        }
        // top level: right after a bare `-w` (the workspace command) its subcommand flags are
        // offered too, before the generic `cur == -*` branch takes over
        let top = format!("        {f})\n            opts=\"",);
        let start = script.find(&top).expect("top-level case");
        let guard = "            if [[ ${cur} == -* || ${COMP_CWORD} -eq 1 ]] ; then";
        let at = start + script[start..].find(guard).expect("top-level guard");
        script.insert_str(
            at,
            &format!(
                "            if [[ ${{prev}} == -w ]] ; then\n                {}\n                return 0\n            fi\n",
                words(" -l -d -a -n -r")
            ),
        );
        let short_flags: String = Cli::command()
            .get_subcommands()
            .filter_map(|c| c.get_short_flag())
            .map(|c| format!(" -{c}"))
            .collect();
        let opts = |label: &str| format!("        {label})\n            opts=\"");
        script = script.replacen(
            &opts(&f),
            &format!("{}{} ", opts(&f), short_flags.trim_start()),
            1,
        );
        script = script.replacen(
            &opts(&format!("{f}__subcmd__workspace")),
            &format!(
                "{}-l -d -a -n -r ",
                opts(&format!("{f}__subcmd__workspace"))
            ),
            1,
        );
        for sub in ["default", "rename"] {
            let label = format!("        {f}__subcmd__workspace__subcmd__{sub})\n");
            if let Some(start) = script.find(&label) {
                let end = start + script[start..].find("\n            ;;\n").unwrap_or(0);
                let block = script[start..end].replace(
                    "compgen -W \"${opts}\" -- \"${cur}\"",
                    &format!("compgen -W \"${{opts}} {names}\" -- \"${{cur}}\""),
                );
                script.replace_range(start..end, &block);
            }
        }
        // The flag forms (`-l`, `--log`, `-w -d`) reach the same case block as the word, so
        // what follows them completes as that command.
        let mut dispatch = String::new();
        for (parent, sc) in flag_forms(&Cli::command(), &f) {
            for form in sc.0 {
                dispatch.push_str(&format!(
                    "            {parent},{form})\n                cmd=\"{}\"\n                ;;\n",
                    sc.1
                ));
            }
        }
        script = script.replacen(
            &format!("            {f},add)\n"),
            &format!("{dispatch}            {f},add)\n"),
            1,
        );
        // Repo names, nicknames and groups of the selected workspace for the commands that take
        // repos; `-w` / `-c` typed before the command are passed through.
        let repos_fn = format!(
            "_{f}_repos() {{\n    local i args=()\n    for ((i = 1; i < ${{#COMP_WORDS[@]}}; i++)); do\n        case \"${{COMP_WORDS[i]}}\" in\n            -w|--workspace|-c|--config) args+=(\"${{COMP_WORDS[i]}}\" \"${{COMP_WORDS[i+1]}}\") ;;\n        esac\n    done\n    {bin} \"${{args[@]}}\" list --names 2>/dev/null\n}}\n\n"
        );
        script.insert_str(0, &repos_fn);
        for sub in [
            "list", "sync", "push", "status", "info", "remove", "move", "set", "rename",
        ] {
            let label = format!("        {f}__subcmd__{sub})\n");
            if let Some(start) = script.find(&label) {
                let end = start + script[start..].find("\n            ;;\n").unwrap_or(0);
                let block = script[start..end].replace(
                    "compgen -W \"${opts}\" -- \"${cur}\"",
                    &format!("compgen -W \"${{opts}} $(_{f}_repos)\" -- \"${{cur}}\""),
                );
                script.replace_range(start..end, &block);
            }
        }
    }
    if shell == clap_complete::Shell::Zsh {
        // `*::names` stops zsh from offering options once a name is typed
        // (`code-sync sync repo --<TAB>` shows nothing); `*:names` keeps them.
        script = script.replace("\n'*::", "\n'*:");
        let func = format!("_{bin}_workspaces");
        let repos = format!("_{bin}_repos");
        script = script.replacen(
            &format!("\n_{bin}() {{"),
            &format!(
                "\n{func}() {{\n    local -a w\n    w=(${{(f)\"{names}\"}})\n    _describe 'workspace' w\n}}\n\n{repos}() {{\n    local -a r sel\n    [[ -n ${{opt_args[-w]}} ]] && sel=(-w ${{opt_args[-w]}})\n    [[ -n ${{opt_args[--workspace]}} ]] && sel=(-w ${{opt_args[--workspace]}})\n    [[ -n ${{opt_args[-c]}} ]] && sel=(-c ${{opt_args[-c]}})\n    [[ -n ${{opt_args[--config]}} ]] && sel=(-c ${{opt_args[--config]}})\n    r=(${{(f)\"$({bin} $sel list --names 2>/dev/null)\"}})\n    _describe 'repo' r\n}}\n\n_{bin}() {{"
            ),
            1,
        );
        script = script
            .lines()
            .map(|l| {
                let ws_value = l.starts_with("'-w+[")
                    || l.starts_with("'--workspace=[")
                    || l.starts_with("'--into-workspace=[")
                    || l.starts_with("'::target")
                    || l.starts_with("':old");
                // the repo positionals of list / sync / push / status / remove / move / set / rename
                let repo_value = l.starts_with("'*:names")
                    || l.starts_with("'*:repos")
                    || l.starts_with("':repo ");
                if ws_value {
                    l.replace(":_default'", &format!(":{func}'"))
                } else if repo_value {
                    l.replace(":_default'", &format!(":{repos}'"))
                } else {
                    l.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
    }
    if shell == clap_complete::Shell::Fish {
        // clap_complete's fish script has no values for positionals (`completions <TAB>`
        // lists files). One line per enum positional, offered only right after the command.
        // ponytail: counts words, so a global flag before the command shifts it.
        let f = bin.replace('-', "_");
        // `code-sync -w <TAB>`: `__fish_<bin>_needs_command` feeds the typed words to argparse,
        // which fails on a trailing `-w` that still waits for its value, so no rule applies and
        // fish lists files. Judge the line without that last word instead.
        let argparse = format!(
            "    argparse -s (__fish_{f}_global_optspecs) -- $cmd 2>/dev/null\n    or return\n"
        );
        script = script.replacen(
            &argparse,
            &format!(
                "    argparse -s (__fish_{f}_global_optspecs) -- $cmd 2>/dev/null\n    or begin\n        set -e cmd[-1]\n        argparse -s (__fish_{f}_global_optspecs) -- $cmd 2>/dev/null\n        or return\n    end\n"
            ),
            1,
        );
        let fish_names = format!(" -f -a \"({bin} workspace list --names 2>/dev/null)\"");
        script = script
            .lines()
            .map(|l| {
                if (l.contains(" -s w -l workspace ") || l.contains(" -l into-workspace "))
                    && l.ends_with(" -r")
                {
                    format!("{l}{fish_names}")
                } else {
                    l.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        script.push_str(&format!(
            "complete -c {bin} -n \"__fish_{f}_using_subcommand workspace; and __fish_seen_subcommand_from default activate switch rename\"{fish_names}\n"
        ));
        script.push_str(&format!(
            "function __fish_{f}_repos\n    set -l cmd (commandline -opc)\n    set -l args\n    for i in (seq (count $cmd))\n        switch $cmd[$i]\n            case -w --workspace -c --config\n                set -a args $cmd[$i] $cmd[(math $i + 1)]\n        end\n    end\n    {bin} $args list --names 2>/dev/null\nend\n"
        ));
        for sub in [
            "list", "ls", "sync", "push", "status", "info", "remove", "move", "set", "rename",
        ] {
            script.push_str(&format!(
                "complete -c {bin} -n \"__fish_{f}_using_subcommand {sub}\" -f -a \"(__fish_{f}_repos)\"\n"
            ));
        }
        for sc in Cli::command().get_subcommands() {
            for a in sc.get_positionals() {
                let vals: Vec<String> = a
                    .get_possible_values()
                    .iter()
                    .map(|v| v.get_name().to_string())
                    .collect();
                if !vals.is_empty() {
                    script.push_str(&format!(
                        "complete -c {bin} -n \"__fish_{f}_using_subcommand {}; and test (count (commandline -opc)) -eq 2\" -f -a \"{}\"\n",
                        sc.get_name(),
                        vals.join(" ")
                    ));
                }
            }
        }
    }
    // Global options a command cannot use are left out of its word list: `faq`, `completions`
    // and `update` touch no workspace, and `--names` on `workspace list` is the completion
    // helper itself. `--dry` is top-level only, so clap already keeps it off the commands.
    for sub in ["faq", "completions", "update"] {
        strip_options(
            &mut script,
            shell,
            bin,
            sub,
            &["-c", "--config", "-w", "--workspace"],
        );
    }
    strip_options(&mut script, shell, bin, "workspace list", &["--names"]);
    strip_options(&mut script, shell, bin, "list", &["--names"]);
    strip_options(&mut script, shell, bin, "ls", &["--names"]); // zsh and fish give the alias its own section
    script
}

/// `(parent case label, (flag forms, child case label))` for every command with a short or long
/// flag form, top level and under `workspace`, in the bash script's naming.
fn flag_forms(cmd: &clap::Command, f: &str) -> Vec<(String, (Vec<String>, String))> {
    fn forms(sc: &clap::Command) -> Vec<String> {
        let mut v = vec![];
        if let Some(c) = sc.get_short_flag() {
            v.push(format!("-{c}"));
        }
        for a in sc.get_visible_short_flag_aliases() {
            v.push(format!("-{a}"));
        }
        if let Some(l) = sc.get_long_flag() {
            v.push(format!("--{l}"));
        }
        v
    }
    let mut out = vec![];
    for sc in cmd.get_subcommands() {
        let child = format!("{f}__subcmd__{}", sc.get_name());
        let fs = forms(sc);
        if !fs.is_empty() {
            out.push((f.to_string(), (fs, child.clone())));
        }
        for nested in sc.get_subcommands() {
            let fs = forms(nested);
            if !fs.is_empty() {
                out.push((
                    child.clone(),
                    (fs, format!("{child}__subcmd__{}", nested.get_name())),
                ));
            }
        }
    }
    out
}

/// Remove `opts` from the completion of `sub` (a command, or `workspace list`) in a generated
/// script: the bash word list, the zsh `_arguments` lines, the fish `complete` lines.
fn strip_options(
    script: &mut String,
    shell: clap_complete::Shell,
    bin: &str,
    sub: &str,
    opts: &[&str],
) {
    let longs: Vec<&str> = opts
        .iter()
        .copied()
        .filter(|o| o.starts_with("--"))
        .collect();
    match shell {
        clap_complete::Shell::Bash => {
            let label = format!(
                "        {}__subcmd__{})\n",
                bin.replace('-', "__"),
                sub.replace(' ', "__subcmd__")
            );
            let Some(start) = script.find(&label) else {
                return;
            };
            let Some(len) = script[start..].find("\n            ;;\n") else {
                return;
            };
            let block = script[start..start + len]
                .lines()
                .map(|l| match l.trim_start().strip_prefix("opts=\"") {
                    Some(rest) => {
                        let kept: Vec<&str> = rest
                            .trim_end_matches('"')
                            .split(' ')
                            .filter(|w| !opts.contains(w))
                            .collect();
                        format!("            opts=\"{}\"", kept.join(" "))
                    }
                    None => l.to_string(),
                })
                .collect::<Vec<_>>()
                .join("\n");
            script.replace_range(start..start + len, &block);
        }
        clap_complete::Shell::Zsh => {
            // every `(name)` section of that command, up to its `&& ret=0`
            // nested sections are indented, so anchor on the `_arguments` line after the label
            let name = sub.rsplit(' ').next().unwrap_or(sub);
            let head = format!("({name})\n_arguments");
            let mut from = 0;
            while let Some(i) = script[from..].find(&head) {
                let start = from + i + name.len() + 3;
                let Some(len) = script[start..].find("&& ret=0") else {
                    break;
                };
                let block = script[start..start + len]
                    .lines()
                    .filter(|l| {
                        !opts.iter().any(|o| {
                            let o = o.trim_start_matches('*');
                            l.starts_with(&format!("'{o}["))
                                || l.starts_with(&format!("'{o}+["))
                                || l.starts_with(&format!("'{o}=["))
                                || l.starts_with(&format!("'*{o}["))
                        })
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
                    + "\n";
                script.replace_range(start..start + len, &block);
                from = start;
            }
        }
        _ => {
            let f = bin.replace('-', "_");
            let cond = match sub.split_once(' ') {
                Some((cmd, nested)) => format!(
                    "__fish_{f}_using_subcommand {cmd}; and __fish_seen_subcommand_from {nested}\""
                ),
                None => format!("__fish_{f}_using_subcommand {sub}\""),
            };
            *script = script
                .lines()
                .filter(|l| {
                    !(l.contains(&cond)
                        && longs.iter().any(|o| {
                            l.contains(&format!(" -l {} ", &o[2..]))
                                || l.ends_with(&format!(" -l {}", &o[2..]))
                        }))
                })
                .collect::<Vec<_>>()
                .join("\n")
                + "\n";
        }
    }
}

/// Where `update` puts the completion script: the standard per-user directory of each shell.
fn completion_target(shell: clap_complete::Shell, bin: &str) -> PathBuf {
    let home = std::env::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let xdg = |var: &str, dflt: &str| match std::env::var_os(var) {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => home.join(dflt),
    };
    match shell {
        clap_complete::Shell::Bash => xdg("XDG_DATA_HOME", ".local/share")
            .join("bash-completion/completions")
            .join(bin),
        clap_complete::Shell::Zsh => home.join(".zfunc").join(format!("_{bin}")),
        _ => xdg("XDG_CONFIG_HOME", ".config")
            .join("fish/completions")
            .join(format!("{bin}.fish")),
    }
}

/// `list`: header (name, file, root) and the repo table from the file alone. With `json` nothing
/// is printed and the same data comes back as one object.
fn list_ws(
    ws: &Workspace,
    global: &Global,
    names: &[String],
    (order, desc, full): (Order, bool, bool),
    json: bool,
) -> Result<serde_json::Value> {
    let rows = list_rows(ws, names, order, desc, &[]);
    let name = config::registry_name(&ws.file);
    if json {
        return Ok(list_block(ws, global, &rows));
    }
    say!("workspace {name}");
    say!("config    {}", ws.file.display());
    say!("root      {}", ws.root().display());
    say!();
    if rows.is_empty() && !names.is_empty() {
        say!("no repo matches {:?}", names.join(" "));
    } else {
        let rows: Vec<(&str, &Workspace, &Repo)> = rows.into_iter().map(|r| ("", ws, r)).collect();
        print_table(&rows, global, full, false);
    }
    Ok(serde_json::Value::Null)
}

/// One workspace's `--json` block: header fields and its rows, numbered.
fn list_block(ws: &Workspace, global: &Global, rows: &[&Repo]) -> serde_json::Value {
    let act = ws.opts(global).activity();
    let v: Vec<serde_json::Value> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let head = committed_at(ws, r);
            serde_json::json!({"no": i + 1, "sync": r.sync, "state": r.state.name(), "verdict": info::repo_verdict(r, head.as_deref(), act), "last_synced": r.updated_at, "last_commit": head, "group": r.group, "name": r.name, "nickname": r.nickname, "submodules": r.submodules, "path": r.path, "url": r.url, "description": r.description.short})
        })
        .collect();
    serde_json::json!({
        "workspace": config::registry_name(&ws.file), "file": ws.file, "root": ws.root(), "repos": v
    })
}

/// The repos `set` and `remove` act on: `names` (name, nickname, path, group label) plus every
/// fork / archived / gone repo when asked, all within `owner` when given. Nothing selected
/// and a name outside the owner are errors.
fn select_paths(
    ws: &Workspace,
    global: &Global,
    names: &[String],
    sel: &Selectors,
) -> Result<Vec<String>> {
    if names.is_empty() && !sel.any() {
        bail!(
            "nothing selected: give repo names, or --forks / --archived / --gone / --state S / --verdict V"
        );
    }
    let group_url = sel
        .owner
        .as_deref()
        .map(|u| github::parse_url(u).map(|t| t.https_url()))
        .transpose()?;
    let keys = ws.resolve_repos(names)?;
    let act = ws.opts(global).activity();
    // the verdict as `list` shows it: the clone's HEAD date when cloned, else the file's
    let verdict = |r: &Repo| info::repo_verdict(r, committed_at(ws, r).as_deref(), act);
    let selected: Vec<String> = ws
        .data
        .groups
        .iter()
        .filter(|g| group_url.as_ref().is_none_or(|u| &g.url == u))
        .flat_map(|g| g.repos.iter())
        .filter(|r| {
            keys.contains(&r.path)
                || (sel.forks && r.fork)
                || (sel.archived && r.archived)
                || (sel.gone && r.state == State::Gone)
                || sel.state.contains(&r.state)
                || (!sel.verdict.is_empty() && sel.verdict.iter().any(|v| v == verdict(r)))
        })
        .map(|r| r.path.clone())
        .collect();
    for (n, k) in names.iter().zip(&keys) {
        if !selected.contains(k) {
            bail!(
                "{n:?} is not under owner {}",
                sel.owner.as_deref().unwrap_or("?")
            );
        }
    }
    Ok(selected)
}

/// The repos `words` select (all when empty), in `--order`, reversed with `desc`. A row stays
/// when any word, ignoring case, is part of the repo's name, nickname, group or path, or of
/// one of `extra` (the workspace's name and id under `--all`): `list to` finds `tools-code-sync`,
/// `list alpha beta` lists both, as names on every command do.
fn list_rows<'a>(
    ws: &'a Workspace,
    words: &[String],
    order: Order,
    desc: bool,
    extra: &[&str],
) -> Vec<&'a Repo> {
    let words: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let mut rows: Vec<&Repo> = ws
        .repos()
        .filter(|r| {
            words.is_empty()
                || words.iter().any(|w| {
                    [
                        r.name.as_str(),
                        r.nickname.as_deref().unwrap_or(""),
                        r.group.as_deref().unwrap_or(""),
                        r.path.as_str(),
                    ]
                    .iter()
                    .chain(extra)
                    .any(|f| f.to_lowercase().contains(w.as_str()))
                })
        })
        .collect();
    order.sort(&mut rows);
    if desc {
        rows.reverse();
    }
    rows
}

/// HEAD's committer date: the clone's when there is one, else what the file recorded at the
/// last sync (`-` is the caller's).
fn committed_at(ws: &Workspace, r: &Repo) -> Option<String> {
    let dir = ws.repo_dir(r);
    if git::is_repo(&dir) {
        git::last_commit(&dir).map(|c| c.date)
    } else {
        r.committed_at.clone()
    }
}

/// The `list` table: `no.`, `sync` (yes / no), then (with `with_ws`) the workspace, then the
/// shared columns.
fn print_table(rows: &[(&str, &Workspace, &Repo)], global: &Global, full: bool, with_ws: bool) {
    let cols: Vec<&str> = config::COLUMNS
        .iter()
        .copied()
        .filter(|c| !config::TUI_ONLY.contains(c) && (*c != "description" || full))
        .collect();
    let ws_width = if with_ws {
        rows.iter()
            .map(|(w, _, _)| w.len())
            .max()
            .unwrap_or(0)
            .max(9)
    } else {
        0
    };
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|(_, ws, r)| {
            let head = committed_at(ws, r);
            cols.iter()
                .map(|c| match *c {
                    "commit" => head.as_deref().map(config::minute).unwrap_or("-".into()),
                    "verdict" => {
                        info::repo_verdict(r, head.as_deref(), ws.opts(global).activity()).into()
                    }
                    _ => config::cell(r, c),
                })
                .collect()
        })
        .collect();
    let widths: Vec<usize> = cols
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let min = match *c {
                "state" => 12,
                "synced" => 20,
                "commit" => 16,
                _ => config::column_label(c).len(),
            };
            cells.iter().map(|v| v[i].len()).max().unwrap_or(0).max(min)
        })
        .collect();
    let line = |no: String, sync: &str, ws: &str, cells: Vec<String>| {
        let mut out = format!("{no:<4} {sync:<4}");
        if with_ws {
            out.push_str(&format!(" {ws:<ws_width$}"));
        }
        for (v, w) in cells.iter().zip(&widths) {
            out.push_str(&format!(" {v:<w$}"));
        }
        out
    };
    say!(
        "{}",
        line(
            "no.".into(),
            "sync",
            "workspace",
            cols.iter()
                .map(|c| config::column_label(c).into())
                .collect()
        )
    );
    for (i, ((ws, _, r), cells)) in rows.iter().zip(cells).enumerate() {
        say!(
            "{}",
            line(
                (i + 1).to_string(),
                if r.sync { "yes" } else { "no" },
                ws,
                cells
            )
        );
    }
}
