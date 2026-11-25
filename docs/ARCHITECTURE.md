# Architecture

One binary crate (`tool-code-sync`) with a library side so integration tests
can drive every module without a terminal. `code-sync` is `src/main.rs`;
`csync` is `src/bin/csync.rs`, which `include!`s it.

## Modules

| file | role |
|---|---|
| `src/lib.rs` | module list, `now()` (RFC 3339 UTC) |
| `src/config.rs` | `normalize()` (lexical `..` folding for paths that may not exist yet), `Global`, `WorkspaceFile`, `Workspace`, `Opts` (overridable knobs, all `Option`), enums `Format`/`Auth`/`SyncMode`/`OnDirty`/`State`/`Kind`; load/save by extension (JSON or TOML, atomic `.tmp` + rename); walk-up lookup; `resolve()` for `-c`/`-w` (path, name or `registry_ids` id)/local marker/`workspace_around()`/default; `absorb_duplicates()` |
| `src/git.rs` | wrappers over `git` on PATH: clone, `submodule update --init --recursive` (count of submodules it checked out), `submodule status --recursive` summed up (`Submodules`: total / uninit / moved), `log -1` of HEAD and of `@{u}` (`Commit`: `last_commit`, `upstream_commit`), `rev-list --count` with an optional `--since`, oldest root commit, `shortlog` author count, `branch -a` counts, `status -b --porcelain` parser, fetch, `pull --ff-only` with diverged detection, head, upstream head, remote url, stash push/pop, log range, plain push. `VERBOSITY` echoes commands at `-V` (`-VV`: outcomes too) |
| `src/github.rs` | URL parsing (`Target`), token lookup, REST listing with `Link: rel="next"` pagination (`ureq`, blocking), one repo (`repo()` -> `RepoInfo`) and `count()` for list endpoints (`per_page=1`, the `rel="last"` page number is the count; `repo_counts` fills releases, contributors, commits on the default branch and since `active_days`), archived/fork filters, `merge_listing()` (new / refreshed / gone, known repos matched by URL so `set --name` survives; upstream names on the group's `removed` list are skipped), `repo_path()` from `structure` (`{kind}` = `archived` / `forks` / empty segment dropped; decided once, the path is the key) |
| `src/sync.rs` | `select()` → `plan()` → `run()`. Plan decides clone / pull / fetch / stash / ask / skip per repo with a reason. Run uses `std::thread::scope` workers, saves the workspace after every repo, emits `SyncEvent`s, appends a history `Run`. `with_submodules()` follows a clone or a pull (also inside the stash path, before the pop) when `Repo::submodules` is on: `; N submodules updated` in the message (N = `checked out` lines git printed), `error` with the hash kept when git refused. `push_plan()` → `push()`: repos ahead of (not behind) upstream get a plain `git push`, sequentially, same events, no workspace write, no history. `move_plan()` → `move_repos()`: new path per repo (`--into DIR/<folder>` or exact `--to`, relative to the destination root, absolute when outside it; a target that is the source folder itself is `already at` within one workspace and a plain entry carry-over into another, no rename; a path the destination workspace already tracks is `target exists: ... (an entry of workspace X)`, so a move never duplicates an entry), folder renamed with `fs::rename`, `path` updated or, with a destination workspace, the entry carried over (`single` group, source `removed` list), saved per repo. `remove_plan()` → `remove()`: entries dropped, folders only when `--delete` and clean + not ahead, emptied `single` groups dropped, workspace saved |
| `src/history.rs` | `code-sync.history.json`, newest first, capped at 50 |
| `src/info.rs` | one repo as `info` and the detail popup show it: `Entry { repo, no, workspace, dir, cloned, status, facts, github, github_loading, act }` with `header()` (`alpha  #3  workspace lab  group tools`) and `rows()` (`Vec<Row>`: `Section(name)` from `SECTIONS` = repo, activity, state, commits, structure, settings, github; `Item(label, value)`, always present, `-` when unknown; `Note(text)` under `github`); `numbered()` gives `2.` / `2.1` (a section's number is its place in `SECTIONS`, so `only(rows, sections)` for a URL outside the workspace keeps the numbers), `divider()` and `text()` the printed lines; `info` prints `text()`, the popup styles `numbered()`; `local(dir, activity)` reads the clone once (local commit, remote commit = upstream tip as of the last fetch, commit counts total / recent, authors, first commit, branch counts, `git submodule status`); `github_rows(RepoInfo)`; `owner_rows(url, Option<Result<OwnerInfo>>, loading, Option<&Group>, activity, workspace)` for an owner (`OWNER_SECTIONS` = owner, listing, workspace; `numbered` looks a section up in `SECTIONS` then `OWNER_SECTIONS`); `days_since` / `span` / `when` / `when_minute` for the dates; `verdict` (`archived` > `active` <= `active_days` > `quiet` <= `quiet_days` > `stale`, `unknown` without a date) and `verdict_line` |
| `src/log.rs` | the event log: `event(file, kind, msg)` appends `<UTC> <kind> <msg>` (never fails a command), `tail(file, n)`; `Workspace::log()` / `log_file()` pick the file (`<stem>.log` next to the workspace file, the file's `log` key overrides, `""` = off). Written where mutations happen: `sync::run` / `push` (summary), `move_repos` (`move`, or `move-out` + `move-in` across workspaces), `remove`; the CLI logs `init`, `add`, `set`, `refresh`, `workspace` |
| `src/faq.rs` | `include_str!` of `docs/FAQ.md`, parsed into rows (`## N. Title` sections, `\| N.M \| question \| answer \| [more](link) \|`); `find(words)` filters. One source: the document is the data, so the two cannot drift |
| `build.rs` | `CODE_SYNC_GIT_HASH` / `CODE_SYNC_BUILD_DATE` for the JSON envelope, `unknown` outside git |
| `src/main.rs` | output layer (`say!`, `jset`/`jpush`/`jdata`, `given()`, `envelope()`; `VERSION_LINE` printed first on a terminal unless `--json`, `-Q`, a data command or the dashboard, as psm does); clap commands; `init` (global settings + workspace file, `--local`), `add` (url / path / `--mine` into the resolved workspace; `add_target` picks `init_dir` for an existing directory, else `init_url`; `--structure` overrides `opts.structure` for this call, `--no-submodules` flips `submodules` off on the repos this call added; `offer_clone` shared tail), `move` (without `--into` / `--to` the last positional is the `--into` folder; names resolved in the current workspace, else in the one other registered workspace that holds them all, which then is the source and the current one the destination, the question naming both; across workspaces a repo gets three plan lines, `move NAME`, `workspace: src:from -> dst:to`, `folder: OLD -> NEW` in absolute paths (or `stays, entry moves`, `not cloned, entry only`); `--into-workspace` loads the destination; a target outside the root is matched against every registered workspace's root, offering that workspace, else a warning and a question; `sync::move_plan` / `move_repos`), `remove` (selection by name / `--forks` / `--archived` / `--gone` within `--owner`, flips the group filters off, then `sync::remove`), `set` (name / nickname / group / description / `--submodules true|false` / `--sync true|false` / `--active-days N` / `--quiet-days N` into `Repo::activity`; targets are names or the `Selectors` (clap `Args`, flattened into `set` and `remove`): `--forks` / `--archived` / `--gone` / `--state S` (`State` is a `ValueEnum`, `dirty` skipped) / `--verdict V` (`info::repo_verdict`, the clone's HEAD date) within `--owner URL`, through the shared `select_paths`; `rename OLD NEW` is rewritten to `set OLD --name NEW` before the match, after `given()` has read the envelope), `refresh` (`do_refresh`, `--removed` takes the group's `removed` names off the list for the listing and puts the unpicked ones back; picker rows and the `new` / `gone` lines carry the day of the last push via `listed_row` / `pushed_day`, the dashboard's `t` message too), `refresh`, `status` (`sync::live_state` from a fresh `git status`, the stored state only as `stored_state` in JSON), `info` (`-i`, so `init` is `-I`; `info_targets` reads a word as a number in the default `list` order, a name / nickname / path / group, the URL as the file has it, then any URL `parse_url` reads: in the file -> that repo, GitHub -> `RepoInfo` only, else an error; `info()` prints one block per repo, `--local` skips GitHub, `--fetch` fetches first; targets that are all URLs, outside every tree and without `-w`, take the registered workspace that has one of them (`workspace_holding`: repo URL or group URL), else no workspace: `info(None, ..)` uses the settings' defaults over `Opts::builtin()`, prints `no workspace`, and only URLs resolve; hosts starting with `github.com` count as GitHub, so `github.com-work` SSH aliases get the counts too), `ls` (file only; `list_rows` + `print_table`, columns `no.` and `sync` yes/no first, then `config::COLUMNS` minus `TUI_ONLY`; words are case-insensitive substrings of repo name / nickname / group / path, any word keeps the row, no match is a line not an error; `--all` concatenates every workspace's rows with the workspace as first column and lets words match the workspace name / id too, JSON stays one block per workspace via `list_block`), `status`, `workspace` (no subcommand = `list`; `default` has the aliases `activate` / `switch`; `renumber`; subcommand flags `-l` / `-d` (`-a`) / `-n` / `-r`), `history`, `faq` (sections and aligned rows from `faq::find`, no workspace needed), command short flags (`short_flag`: `-s` = `sync` and so on; `config` (paths: `global_path`, `workspaces_dir`, `resolve` for the current file, its history and log, the default), `log` (`long_flag = "log"`, so `--log` is the command: tail of the event log, `--path`, `--set PATH` writes the `log` key; `workspace rename` moves the file; `-w` and `-c` belong to global options, so `main()` rewrites a bare `-w` / `-c` / `--config` among the leading flags, one with no value after it, to `workspace` / `config` before clap parses: `-w`, `-w -l`, `-w -d s1` reach the command, `-w s1 -l` the selector; `given()` reports a bare `workspace` as `workspace.list`; in a terminal without `--json` a bare `-w` instead runs `pick_workspace` (current, else default, preselected) and opens that workspace's dashboard), `completions` (`completion_script()`: `clap_complete` script named after argv[0], so `csync` gets its own; four `clap_complete` 4.6 gaps patched in the text: bash case labels for the hyphenated name, zsh `*::` rest-positionals that hide options, fish values for enum positionals, fish `needs_command` failing on a trailing valued option; plus the dynamic workspace names, see "Checks outside cargo"), `update` (post-install: global file rewritten when `version < config::VERSION`, every registered workspace file re-saved, both binaries' completion scripts written to `completion_target()`); inquire prompts (confirm, multi-select picker, dirty question); prints `SyncEvent`s one line per repo. The dirty question runs on a worker thread while the printer thread keeps writing lines, so both take `PROMPT` (a `Mutex<()>`): no line lands while inquire holds the terminal in raw mode (it would staircase), and two questions queue |
| `src/tui/mod.rs` | ratatui + crossterm loop: drain messages, draw, poll keys (100 ms); panic-safe restore via `ratatui::init()` |
| `src/tui/app.rs` | `App` state and reducer: `handle(Msg)` for worker messages (`Msg::Github` lands the popup's GitHub facts; `open_detail` reads `info::local` and spawns the fetch), `key(Key)` for key presses, screen stack, search, rows sorted by `Order::sort`, column prefs (`COLUMNS`, `[tui]` in the workspace file), background `git status`, `start_sync()`, `start_listing()`, settings cycling incl. format switch, `e` edit popup (`EDIT_FIELDS`, `commit_edit` applies `set` rules, `path` via `sync::move_plan`/`move_repos`). Terminal-independent (`Key` enum) so tests can drive it |
| `src/tui/dashboard.rs` | repo table (visible columns in the user's order), detail popup, edit popup, dirty prompt popup |
| `src/tui/progress.rs` | sync progress popup: counters, filtered lines, changelog |
| `src/tui/workspaces.rs` | workspaces popup and history popup |
| `src/tui/settings.rs` | settings popup, `C` columns popup, `?` help popup (`app::HELP` text) |

Tests: `tests/config.rs` (round trip JSON and TOML, precedence, walk-up,
resolve order, absorb), `tests/git.rs` (porcelain parser; clone/fetch/pull/
diverge/stash against a temp bare repo), `tests/github.rs` (URLs, Link
header, fixture listing + merge), `tests/sync.rs` (the whole state machine
against a bare remote: clone, ff, fetch mode, dirty ask/fetch/stash/skip,
diverged, error), `tests/submodules.rs` (a bare remote with a file://
submodule: off, on after the fact, pointer bump, fetch mode, fresh clone;
its own binary because the spawned `git clone` needs `protocol.file.allow`
from a throwaway `GIT_CONFIG_GLOBAL`), `tests/tui.rs` (reducer and a headless render of every
screen through `TestBackend`), `tests/info.rs` (span / verdict / thresholds,
clone facts against a temp remote, `Link: rel="last"` paging),
`tests/render_snapshot.rs` (prints the dashboard), `tests/faq.rs` (FAQ.md rows
numbered in order, word and number filter). No test touches the network; the
GitHub side of `info` is checked by hand.

## Flow

```
main / tui ──► config::resolve ──► Workspace
                 │
 add/refresh ──► github::list_* ──► merge_listing ──► Workspace.save
                 │
 sync ──► sync::select ──► sync::plan (git status per repo) ──► sync::run
                                                               │ workers (thread::scope)
                                                               ├─ git clone/fetch/pull/stash
                                                               ├─ Workspace.save after each repo
                                                               └─ SyncEvent ──► CLI printer | TUI reducer
```

`sync::run` asks GitHub once per touched repo (`github::meta`, outside the
workspace lock, after the git work) and writes the answer with
`Repo::apply_meta` next to the hash, so an archived or renamed-default-branch
repo is caught by the next sync, not only by `refresh`.

`sync::run` never prints and never asks directly: the dirty question is a
callback (`&dyn Fn(&str) -> OnDirty + Sync`). The CLI passes an inquire
prompt; the TUI passes a closure that sends `Msg::Dirty { reply }` to the UI
thread and blocks on the reply channel, so only that worker waits while the
others continue.

## Decisions

- **Shell out to git**, no libgit2: reuses the user's SSH agent, credential
  helper and config; the same choice git-same made.
- **No async**: discovery is a handful of blocking requests (`ureq`); sync
  parallelism is `std::thread::scope` with a `Mutex<VecDeque>` work queue.
- **Workspace file is the state**: `updated_at` / `update_hash` / `state`
  live next to the repo entry (decision 5 in the plan). Saved after every
  repo under one mutex. `ponytail: one Mutex around the whole workspace;
  per-repo locking if 32 threads contend.`
- **Repo key is `path`**, not `name`: two owners can share a repo name.
  A word on the command line resolves through `Workspace::find_repo`:
  name, then `nickname`, then path, first hit wins, else `resolve_repos`
  expands it as a `group` label (every repo carrying it); every selector
  (`sync::select`, `status`, `list`, `move`, `remove`, `set`, `rename`) goes through
  it (`resolve_repos` errors on an unknown word). `description_custom`
  stops `merge_listing` from overwriting a hand-written description.
  Listed repos are matched by URL on `refresh`, so `name` is free to
  change; the `removed` list holds `upstream_name()` (last URL segment).
  `config::Order` holds the one sort key (`list --order` and the dashboard
  share it; default: grouped repos first, by group then name).
- **One column list**: `config::COLUMNS` fixes the order for `list` and the
  dashboard (identity, git status, state / last synced / local commit, locations, description); `column_label` the header text, `cell` the file-backed values. `local commit` is HEAD's `%cI` to the minute (`config::minute`): `list` reads it from the clone (`git::last_commit`, its one git call) and the dashboard from `git::Status::committed_at` (filled by `git::status`); both fall back to `Repo::committed_at`, written by `sync::run` next to `update_hash` and by `add` from a folder, so a repo not cloned here still shows a date. `verdict` is `info::repo_verdict` (last GitHub push, else that HEAD date; the repo's thresholds over `Opts::activity`), computed in `print_table` / `list_block` (they take `Global` for it) and `dashboard::draw`, not in `cell`.
  `list` drops `TUI_ONLY` (git status) columns, the dashboard hides `OPT_IN`
  by default. Reorder once, both follow. Both lead with `no.`: the row in the
  default (`Order::Group`) order, fixed while the dashboard is re-sorted
  (`Workspace::list_no`, also the detail header's `#n`, the `:` jump and `remove`'s `#no`; `App::jump` keeps the cursor from before `:` so `esc` restores it).
- **Dashboard columns** are a workspace preference: `[tui] order` and
  `[tui] columns` (visible names in display order) in the workspace file,
  written by the `C` popup, omitted while at the defaults. A column the file
  does not name (hidden, or added after the file was written) is placed where
  `COLUMNS` puts it, after the nearest listed column before it, so a new
  column shows up next to its neighbours and not at the end. `name` cannot be
  hidden; `path`, `url` and `description` are opt-in. `ponytail: column widths
  are a fixed match on the name; no per-user width setting.`
- **Edit popup** (`e`) is the TUI face of `set` and `move`: one field at a
  time, saved on `enter`; the detail popup's `d` / `u` / `m` toggle the
  enum and bool fields (`on_dirty`, `auth`, `submodules`). `url` is normalised through `github::parse_url`
  (https form stored, `ssh_url` derived). `ponytail: a one-line editor over a
  `Vec<char>`; no selection, no history.`
- **Formats by extension**: one struct, `serde_json` or `toml` chosen by the
  file name, written back the same way. TOML has no `null`, so optional
  fields are omitted in both formats. TOML everywhere by default (decision 8;
  JSON via `--format json` / `defaults.format`). The `toml` crate drops
  comments on save; `toml_edit` was not added because the global file is
  rewritten only by `init`, `workspace default`, the TUI format switch and
  `update` when the schema moved on.
- **Schema version**: `config::VERSION` (1) is written into every file and
  read back with a serde default. `update` is the one migration entry point
  (`just install` runs it after `cargo install`, like psm); today it only
  re-saves files, so new keys get their defaults. `ponytail: no per-version
  steps yet; a `match` on the old version goes into the update handler when a
  key changes meaning.`
- **Workspace files live in the global dir** (`~/.config/code-sync/workspaces/<folder>.toml`,
  `-2`, `-3` suffix when another folder of that name is registered, `root` absolute) unless `init --local` puts `code-sync.toml` in the folder
  (`root = "."`). The registry (`workspaces`, `default_workspace`) holds file
  paths; a directory entry (older registries) still resolves via its marker
  file (`registry_file`). `-w NAME` matches the file stem, or the folder name
  for a local file (`registry_name`); `-w ID` matches the short id
  (`Global::ids`, stored in the settings file: `assign_ids` hands a new
  entry the next free number for its letter and drops ids of gone entries,
  on `load_global` and `init`; removing a workspace leaves a gap, so ids
  never shift; `renumber_ids` closes gaps on request; a name beats an id).
  Without `-w`: a local marker found by walking up, else
  `workspace_around()` (the registered workspace whose root contains cwd,
  the deepest when nested; loads every registered file, a few small reads),
  else the default. `workspace list` marks default `*` and current `>`.
  History sits next to the workspace file as `<stem>.history.json`.
- **Duplicates fold into the owner group**: a `single` repo later covered by
  its owner's listing keeps its sync flag, hash and `on_dirty` but moves
  under the owner (`absorb_duplicates`).
- **Nothing is deleted unless asked**: `refresh` marks `gone`; `remove`
  drops entries and deletes a folder only with `--delete` and only when
  `git status` shows it clean and not ahead. No force.
- **Moving is a rename**: `move` calls `fs::rename` on the clone folder and
  rewrites `path`; nothing inside the tree is read or written, so dirty
  trees move too. Across workspaces the entry is carried as a `single`
  group (not the owner group, or the destination's `refresh` would list the
  whole owner). `ponytail: same filesystem only, no copy+delete fallback;
  no re-layout by pattern (add `--structure` to move when asked); no
  auto-created workspace for a folder outside every root, `init --root`
  first.`
- **Removed repos are remembered**, per group, as `removed: Vec<String>`
  (names). `merge_listing` skips those names, so `refresh` and a re-`add`
  do not resurrect them; `refresh --removed` lists them as `new` for the
  picker and puts the unpicked ones back. `ponytail: flat name list, no
  date or reason, names not paths (unique within an owner); a struct with
  `removed_at` if anyone asks why a repo was removed, a path key if two
  groups ever share names.`
- **Default `sync_mode` is `pull`** (fast-forward clean repos); dirty repos
  go through `on_dirty`, default fetch only. Nothing resets, cleans or
  force-pulls; diverged is reported, not resolved.
- **Activity is a verdict with three numbers behind it**: `info` calls a repo
  `active` / `quiet` / `stale` by the age of its last push against
  `Activity { active_days, quiet_days }`, resolved repo (`Repo::activity`,
  via `set`) over workspace over `[defaults.activity]` over 90 / 365, the same
  `Opts` ladder as every other knob. `active_days` doubles as the window of
  the recent-commit count, so one number answers "how busy lately". Facts
  come from the clone when there is one (works for any host, no network) and
  from GitHub when the URL is GitHub and `--local` is not given. The popup
  shows exactly `info::Entry::rows()`, nothing of its own: the clone is read
  once when it opens, GitHub on a thread that sends
  `Msg::Github { path, result }` back, dropped when the cursor moved on (the `I` owner popup does the same with `github::owner` and `Msg::Owner { url, result }`, keyed by the owner URL), so a
  keypress never waits on the network (`App::offline`, set by
  `CODE_SYNC_OFFLINE`, read by `github::offline()`, keeps tests and air-gapped runs from asking; `github::fetch_meta` honours it too). `ponytail: pushed_at from GitHub beats the
  local commit date as "last push"; a fetched upstream date would be more
  exact for repos the file has never refreshed.`
- **Submodules are a per-repo flag**: `Repo::submodules` (default `true`,
  always serialised so older files pick the key up on their next save) runs
  `git submodule update --init --recursive` after a clone or a pull, the two
  moments the superproject's tree moved. Fetch-only and skip leave the
  submodules alone: the recorded commit did not change and a dirty tree is
  never touched. `set --submodules`, the dashboard's `m` in the detail popup.
  `ponytail: no workspace or global default for it, one knob per repo; the
  old `defaults.clone.submodules` key is ignored (it only drove
  `--recurse-submodules` on clone). A `--recursive` depth limit or
  `--remote` tracking if anyone asks.`
- **One global `--dry`** instead of a `-n` per command: every planning
  command (`sync`, `push`, `remove`) prints its plan and returns before
  acting; `add` and `refresh` run their listing on the in-memory workspace
  and skip the save, picker and clone. `ponytail: init, update and workspace
  default ignore it; they print what they write anyway.`
- **One JSON envelope, psm's shape**: `--json` sets a process-wide flag;
  text output goes through the `say!` macro (silent under the flag) and
  commands put their result into `data` with `jset` / `jpush` / `jdata`.
  `main` parses once with clap matches, derives `command` (dotted path)
  and `options` (every id given on the command line, psm's `given()`),
  and prints the document after the command returns, error included.
  `build.rs` stamps commit and build date into the `code-sync` block.
  `serde_json` has `preserve_order` on, so the envelope keeps that key
  order and `data` comes last, however long it is.
  `ponytail: a global Mutex<Value> instead of threading a sink through
  every function; fine for a CLI that prints once.`
- **EPIPE is not a crash**: `main` sets a panic hook that exits 0 when the
  payload says `Broken pipe`, so `code-sync ls | head` stays quiet.
  `ponytail: no libc dependency for SIGPIPE; the hook is enough.`
- **Event log next to the workspace file**, not under `$XDG_STATE_HOME`:
  one folder holds a workspace's file, history and log, `-c` lists them,
  `rename` moves them. Plain text so shell tools read it; append-only.
  `ponytail: no rotation; add a size cap in log::event if a file ever grows
  past a few MB.`
- **Two axes per repo**: `state` is the relation to upstream (`new`,
  `up-to-date`, `ahead`, `behind`, `diverged`, `missing`, `gone`, `error`),
  `dirty: bool` the working tree at the last sync. `State::Dirty` only
  survives as a legacy value: `Workspace::load` maps it to `up-to-date` +
  `dirty`, `behind` reads the old `needs-update` through a serde alias.
  `sync::live_state` gives the relation from a fresh `git status`,
  `Status::dirty()` the tree; `status` shows both live, `list` and the
  dashboard the stored pair (`tree` column).
- **TUI is a reducer**: `app.rs` has no terminal code; `mod.rs` maps
  crossterm keys to `Key` and draws. Tests feed `Msg`/`Key` and read state,
  or render into `TestBackend`. `ponytail: one match over Key per screen in
  app.rs; split per screen past ~400 lines.`
- **The inquire picker stayed** for CLI prompts (`refresh`, `add --mine`,
  the dirty question); `select` opens the dashboard. `esc` in a `pick` is
  an error (`cancelled, nothing changed`), not an empty choice: the callers
  save after the picker, and an empty choice would write the new repos as
  unchecked, so the next `refresh` would find nothing new to offer. `esc`
  in `confirm` and the dirty question stays the default answer (the dirty
  one runs mid-sync on a worker thread).
- **Not built** (from git-same, deliberately): discovery cache with TTL,
  setup wizard, macOS app, Finder badges, launchd monitor, `reset`, provider
  trait. GitLab is a later `gitlab.rs` next to `github.rs`; `Kind` already
  has room.

## Checks outside cargo

`rust-toolchain.toml` pins stable 1.100.0 (`rustfmt`, `clippy`, minimal profile): one toolchain for `just check`, the install and CI, so a clippy lint that lands in a newer stable does not fail a build elsewhere first.

`docker/completions/` builds both binaries in a `rust` image and runs the
generated bash, zsh and fish scripts in the real shells against
`cases.txt` (`just test-completions`); `docker/README.md` has the
mechanics. `tests/cli.rs` keeps textual anchors on the scripts so the
usual `cargo test` catches a renamed command without Docker. Aliases must be `visible_alias`, hidden ones get no completion.
Workspace names and ids are dynamic: `completion_script()` makes the
scripts call `<bin> workspace list --names` (hidden flag, ids then names,
one per line) for `-w` / `--workspace`, `--into-workspace` and the
`workspace default|rename` positionals (bash `compgen -W`, a zsh
`_<bin>_workspaces` helper, fish `-f -a "(...)"`; fish's
`__fish_<bin>_needs_command` is also made to retry `argparse` without a
trailing `-w` / `-c` that still waits for its value, else files win). The Dockerfile
registers one workspace (`lab` = `l1`) so `cases.txt` can see them. In
bash the word lists also carry the commands' flag forms (`-s`) and, right
after a bare `-w`, the workspace subcommand flags `-l -d -a -n -r`; zsh and
fish stay without flag forms (`clap_complete` leaves them out).
`strip_options()` takes out of a command's completion what it cannot use
(`-c`/`-w` on `faq`, `completions`, `update`; the internal `--names` on
`workspace list`) in all three scripts; `--dry` is a top-level flag, so
clap keeps it off the commands by itself; the `Shell` enum limits
`completions` and `update --shell` to bash, zsh and fish. Repo names,
nicknames and groups come from the hidden `list --names` through a helper
in each script (`_<bin>_repos`, `_<bin>_repos`, `__fish_<bin>_repos`) that
forwards a `-w` / `-c` typed before the command; wired to the repo
positionals of `list`, `sync`, `push`, `status`, `remove`, `move`, `set`,
`rename` (not `add`, which takes URLs and paths). In bash, `flag_forms()` adds the
commands' flag forms to the dispatch `case`, so `-l <TAB>` completes as
`list` and `-w -d <TAB>` as `workspace default`; zsh and fish do not know
the flag forms. `ponytail:` a bare `-w` directly followed by `-d` is not
dispatched in bash (the loop has no lookahead); type `workspace default`.

`docker/demo/` records the documentation's pictures and film with VHS
(`just demo`, `just features`): scenes typed into a made-up world that
`make-lab` builds in the container (three workspaces, local bare
repositories behind GitHub URLs through git's `url.insteadOf`, no network);
`docker/README.md` has the mechanics. One set of scenes gives both the
stills of `docs/FEATURES.md` and `docs/assets/demo.gif`, so they cannot show
different programs. `docs/FEATURES.md` is written by hand; `tests/features.rs`
keeps its pictures, the scenes' `Screenshot` lines and the files under
`docs/assets/features/` the same set, and its README links pointing at real
headings. `build.rs` takes the commit hash from `CODE_SYNC_GIT_HASH` when
it is set, for builds without `.git` (the image).

## Relation to git-same

Shape borrowed from [git-same](https://github.com/zaai-com/git-same) (MIT):
workspace marker found by walking up, global defaults + workspace overrides,
plan-then-act with a dry run, fetch/pull modes with ff-only, skip-dirty
semantics, `status -b --porcelain` parsing, parallel sync, the dashboard /
progress / settings / workspaces screens. Nothing was copied; the pieces
were re-implemented from reading. The feature-by-feature comparison is in
`.private/docs/code-sync-plan.md` ("Coverage").
