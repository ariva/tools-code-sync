# code-sync
[Features](docs/FEATURES.md) · [Install](#install) · [Support](#buy-me-pizzacoffeetea) · [Quick start](#quick-start) · [Commands](#commands) · [Dashboard](#dashboard) · [Configuration](#configuration) · [Tokens](#tokens) · [Development](#development)

Keep a set of git repositories cloned and up to date.

Point it at a GitHub user or organisation, a single repository, your own
account, or a folder of existing clones. It records every repository in a
workspace file, clones what is missing, and from then on `code-sync sync`
fast-forwards clean clones and fetches the rest. A terminal dashboard shows
every repo with its branch, ahead/behind counts, local changes, last sync
time and commit, and lets you turn repos on and off.

Local changes are never overwritten. The first time a dirty repo is met you
are asked how to handle it (fetch only, stash/pull/pop, or skip); the answer
is stored for that repo. The default is fetch only. Committed work goes the
other way with `code-sync push`: a plain push for every repo that is ahead of
its upstream.

`csync` is the same program under a shorter name.

![code-sync in a made-up workspace: init and add of six repos, status, a dry run and a sync that asks about a dirty repo, the dashboard with filter and detail popup, a sync from the dashboard with its changelog and history, push](docs/assets/demo.gif)

**Every feature with a picture: [docs/FEATURES.md](docs/FEATURES.md).** Worked
examples in `docs/USAGE.md`, common questions in `docs/FAQ.md`.

## Buy me Pizza/Coffee/Tea
* Like what I do? code-sync is free and stays free. If it saved you time or allowed you to be more productive, you can support the next release: **[Buy me a coffee ☕](https://buymeacoffee.com/ariva)** — or scan the code.

<p align="center"><a href="https://buymeacoffee.com/ariva"><img src="docs/assets/bmc_qr.png" alt="Buy me a coffee — QR code" width="140"></a></p>

## Support
* Have a question, found a bug, or want to suggest a feature? Send me a message: **arunas.work.hg [ AT ] [g] [m] [a] [i] [l] [.] [c] [o] [m]**.

## Install

```bash
cargo install --locked --git https://github.com/ariva/tools-code-sync   # installs code-sync and csync
```

Not on crates.io; the same command upgrades (`--locked` builds with the
versions in `Cargo.lock`). From a checkout: `just install`. Needs `git` on PATH. `gh` is optional (see Tokens).

After every install or upgrade:

```bash
code-sync update                     # files to the current schema + completions for $SHELL
```

It writes completion scripts for both `code-sync` and `csync` to the shell's
per-user directory (bash `~/.local/share/bash-completion/completions/`, zsh
`~/.zfunc/` with `fpath=(~/.zfunc $fpath)` before `compinit`, fish
`~/.config/fish/completions/`); `--shell` picks another shell. To place them
yourself: `code-sync completions bash|zsh|fish` prints the script.

## Quick start

```bash
cd ~/src
code-sync init                                   # global settings + a workspace for ~/src, made the default
code-sync add https://github.com/example-corp            # every repo of an owner (offers to clone)
code-sync add git@github.com:example-corp/widgets.git     # one repo, over ssh
code-sync add ../old-clone                                # an existing clone (or a folder of clones, --depth N)
code-sync remove --forks --owner https://github.com/example-corp --delete   # drop the forks again, folders too
code-sync                                                 # dashboard
code-sync sync                                            # later: get the latest code
code-sync status                                          # no network: branch, ahead/behind, changes
code-sync --dry sync                                      # the plan only; --dry works for push, add, move, remove, refresh too
```

`init` writes `~/.config/code-sync/settings.toml` (once) and
`~/.config/code-sync/workspaces/<folder>.toml` (the repo list and sync state,
`root` = the folder; a second folder of the same name gets `<folder>-2.toml`). Inside that folder
tree every command finds it. Outside every workspace tree a terminal gets a
picker over the registered workspaces (the default preselected, `enter` picks,
`esc` cancels); with one registered workspace that one is used, and `--json`,
`-Q` or a pipe take the default (the only one when there is one) without
asking; `info` given only URLs never asks (the workspace that has the URL, else none); `-w NAME` skips all that. Prefer the file next to the code? `code-sync init --local`
puts `code-sync.toml` in the folder instead; commands run inside that tree
find it by walking up.

## Commands

```
code-sync                                     dashboard (TUI) in the current workspace
code-sync init [--local] [--name N] [--no-default] [--root DIR] [--auth https|ssh] [--format toml|json]
code-sync add <url|path>... [--depth N] [--include-archived] [--include-forks] [--structure PATTERN] [--no-submodules] [-y]
code-sync add --mine [...]                    own repos + orgs via token
code-sync move <NAME|PATH>... DIR | --into DIR | --to PATH [--into-workspace NAME] [-y]   move clone folders, keep everything else
code-sync remove [NAME|PATH...] [--forks] [--archived] [--gone] [--owner URL] [--delete] [-y]
code-sync sync [NAME|PATH...] [--all] [--fetch-only] [--pull] [-j N] [--refresh] [-y]
code-sync push [NAME...] [--all] [--no-fetch] [-y]   push repos ahead of upstream (plain push)
code-sync set <REPO>... [--name N] [--nickname N] [--group G] [--description TEXT] [--submodules true|false] [--sync true|false] [--active-days N] [--quiet-days N]   rename, nickname, group, description ("" clears), submodules, sync on/off, activity thresholds
code-sync rename <REPO> <NAME>                same as `set REPO --name NAME`
code-sync list | ls [WORD...] [--all] [--order COL] [--asc|--desc] [--full]   repos from the file, words filter; --all: every workspace, one table
code-sync status [NAME...] [--fetch] [--uncommitted] [--behind] [--full]
code-sync info <REPO|NO|URL>... [--fetch] [--local]   one repo in depth: entry, verdict, live state, local and remote commit, commits / authors / age, branches, submodules, GitHub counts, active | quiet | stale
code-sync refresh [--removed] [-y]            re-list GitHub groups: new repos, gone repos
code-sync select | tui                        dashboard
code-sync workspace [list | default [PATH|NAME|ID] | default --clear | renumber | rename OLD NEW]   no subcommand = list; `activate` / `switch` = `default`
code-sync history [-n N]                      last sync runs
code-sync update [--shell bash|zsh|fish]      after install: files to current schema, completions
code-sync completions bash|zsh|fish           completion script to stdout
code-sync faq [WORDS...]                      common questions and the command that answers each (docs/FAQ.md)
code-sync config                              where the files are: settings, workspaces dir, current and default workspace (also bare -c)
code-sync log [-n N] [--path] [--set PATH]    the workspace's event log: what changed and when (also --log)
```

Short forms: `-I` init, `-a` add, `-m` move, `-s` sync, `-p` push, `-l`
list, `-i` info, `-S` status, `-r` refresh, `-H` history, `-u` update, `-f`
faq, `-C` completions (`-C bash`).
`code-sync -s alpha` is `code-sync sync alpha`. A bare `-w` (no name
after it) is the `workspace` command: in a terminal it shows the picker
(current workspace preselected, else the default; `enter` opens that
workspace's dashboard, `esc` cancels), under `--json` or a pipe it lists.
The subcommands have short forms too: `-w -l` list, `-w -d NAME` /
`-w -a NAME` default (activate), `-w -r OLD NEW` rename. With a name, `-w` stays the selector: `-w lab -l`
lists workspace `lab`.

Shell completion offers workspace names and ids after `-w`,
`--into-workspace` and for `workspace default|rename`, and repo names,
nicknames and groups of the selected workspace after `list`, `sync`,
`push`, `status`, `remove`, `move`, `set` and `rename` (`gss -w lab sync <TAB>`;
bash, zsh, fish ask the installed binary at completion time). In bash the
flag forms are offered too (`-<TAB>`, `-w -<TAB>`) and understood, so `gss
-w lab -l <TAB>` completes like `list`. An alias (`alias gss=code-sync`) needs
one line after sourcing the script: `complete -F _code__sync gss`. Run
`code-sync update` after an upgrade so the installed scripts match.

On a terminal every command a person reads opens with the version line,
`code-sync 1.0.0 (built 2026-10-19, commit 8f270a3)`, then a blank line.
Output that is piped or redirected, `--json`, `-Q`, `completions`, `log
--path` and the dashboard do without it, so scripts see data only.
`-v` / `--version` prints the same line, `-h` starts with it.

Global flags, accepted before or after the command: `-c/--config FILE` (use this workspace file; bare `-c` prints where the files are),
`-w/--workspace PATH|NAME|ID` (a registered workspace; bare `-w` is the `workspace` command), `-V` (echo every git
command with its folder, `+ git -C DIR ...`; `-VV` adds each outcome), `-Q`, `--json`. `--dry` goes
before the command only (`code-sync --dry sync`). Completion offers each
command just what it can use: `faq`, `completions` and `update` take no
workspace selector, `--dry` is not offered after a command, and
`completions` lists bash, zsh and fish.

Every registered workspace has a short id: the first letter of its name
and a number (`repos` = `r1`, `storytold` = `s1`, the next s-name = `s2`).
`workspace list` shows it; it works wherever a name does: `-w s1`,
`workspace activate s1`, `move alpha --into-workspace r1`. A name wins
when both match. Ids are handed out once and stored in `settings.toml`
(`[ids]`), so they never move under you: remove `s2` and `s1`, `s3` stay
`s1`, `s3`; the next s-workspace becomes `s4`; `workspace rename` keeps the
id too. `workspace renumber` (bare `-w -n`) gives them out again from the
current names in registry order and prints every change.

`--json` turns every command into one JSON document on stdout (nothing
else is printed there), same envelope as psm:

```json
{
  "code-sync": { "version": "1.0.0", "built": "2026-10-15", "commit": "5e3df62", "schema": 1 },
  "command": "move",
  "options": { "names": ["alpha"], "into": "vendor", "dry": true },
  "workspace": "/home/me/.config/code-sync/workspaces/lab.toml",
  "started": "2026-10-15T19:31:08Z",
  "elapsed_ms": 3,
  "data": { "plan": [ { "name": "alpha", "from": "alpha", "to": "vendor/alpha", "skip": null } ], "skipped": 0 }
}
```

`command` is the canonical path (`ls` reports `list`, `workspace list` is
`workspace.list`, no command is `list`); `options` holds what was typed, by
clap id; `workspace` is the resolved file or null. `data` per command:
`init` {settings, workspace, root, default}, `add` {new, repos, summary},
`sync` / `push` {plan, repos, summary}, `set` / `rename` {repos}, `move` / `remove` {plan, moved |
removed, deleted, skipped}, `refresh` {new, gone, removed_hidden}, `status`
rows, `list` {workspace, config, root, repos} or an array, `workspace list`
rows (id, name, file, root, default, current, repos, last_synced), `workspace default` {default}, `config` {config_dir, settings, workspaces_dir, workspace, history, log, default, xdg_config_home}, `log` {file, entries}, `history` runs, `update` {settings,
workspaces, completions}, `completions` {shell, binary, script}, `faq` rows
{number, section, question, answer, more}. A failed
command keeps the envelope, adds `error` and exits non-zero. The dashboard
never opens under `--json`.

`--dry` goes before the command and changes nothing: `sync` prints its plan
(`clone`, `pull`, `fetch`, `stash`, `ask`, `skip` with a reason), `push`,
`move` and `remove` theirs, `add` lists the repos it would record (`add NAME PATH`,
listing or folder scan still runs, no clone), `refresh` lists `new` / `gone`
with the day of each repo's last push, without touching the file or asking. Without a command it opens the
dashboard with its dry-run setting on. Other commands ignore it.

- `init`: creates the global settings file if missing, then a workspace for
  the current folder (`--root DIR` for another) and makes it the default.
  Rerunning is a no-op. A second folder with the same name becomes
  `<name>-2` (then `-3`...); `--name` picks one yourself.
  `--local` keeps the workspace file in the folder and leaves the default
  alone. Both kinds are listed by `workspace list` (with their id) and
  usable with `-w NAME` or `-w ID`. Without `-w`, a command uses the
  workspace whose root folder you are in (a local `code-sync.toml` found by
  walking up first, then the registered root containing the cwd, the
  deepest one when nested), and only outside every root the default.
  `workspace list` marks the default `*` and the current one `>`.
- `add`: one path segment is an owner (org tried first, then user); two
  segments or `git@host:o/r.git` is a single repo (`git@` / `ssh://` set
  `auth: ssh` for that repo). A single GitHub repo gets the same metadata a
  listing gives (fork, archived, default branch, last push, description), so
  it lands in `forks/` or `archived/` like a listed one and `remove --forks`
  / `info` know it; a failed request (private repo without a token, offline)
  leaves the fields empty, `refresh` fills them later. A local path is one clone or a folder of clones
  (`--depth`); a clone outside the workspace root is stored with an absolute
  path. `--mine` adds your own repos and orgs (token needed, picker for orgs).
  Known repos keep their fields; a single repo later covered by its owner's
  listing is folded into that group. Archived repos and forks are listed only
  with the flags and land in `<owner>/archived/` and `<owner>/forks/`
  (`{kind}` in `structure`; a repo archived later keeps its folder, only the
  flag changes). `--structure PATTERN` sets the clone path for the repos
  added by this call only: the same placeholders, or a fixed folder for one
  repo (`add https://github.com/o/r --structure tools/r`). Known repos are
  never moved. `--no-submodules` stores `submodules = false` for the repos
  added by this call, so the clone it offers right away skips `git submodule
  update` too (later: `set NAME --submodules true|false`). Without `-y` on a terminal it asks before cloning;
  non-interactive runs clone.
- `move`: `--into DIR` puts every named repo at `DIR/<its folder name>`
  (`move alpha delta-data --into vendor` gives `vendor/alpha`,
  `vendor/delta-data`); without `--into` / `--to` the last word is that
  folder (`move alpha delta-data vendor`, `move alpha .`); `--to PATH` is
  the exact new path for one repo.
  Paths are relative to the workspace root unless absolute. The folder is
  renamed in place (uncommitted changes travel with it, same filesystem
  only), the entry's `path` is updated, sync flag / `on_dirty` / hash stay.
  Skipped: already there, target exists (on disk, or as the path of another entry, in the destination workspace too). Not cloned yet: entry only. Asks
  unless `-y`; `--dry` shows `move NAME OLD -> NEW` (across workspaces three lines: `move NAME`, `workspace: WS:OLD -> WS:NEW`, `folder: ...`). Exit code 1 when
  anything was skipped. A name that is not in this workspace but in one
  other registered workspace is moved from there into this one (`cd
  ~/code/vendor && code-sync move alpha --into .` takes `alpha` out of
  `lab`): the plan has three lines per repo, `move alpha`, `workspace:
  lab:alpha -> vendor:alpha` and `folder: OLD -> NEW` with the change on disk
  in absolute paths (or `folder: stays, entry moves` when the clone is
  already in place, or `folder: not cloned, entry only`),
  the question reads `Change the workspace of [alpha] from [lab] to
  [vendor]?` (repo and workspace names in brackets), `-y` answers it.
  `--into-workspace NAME|PATH` (a registered workspace) moves the repos into
  that workspace: `--into` / `--to` are then relative to its root, the entry
  leaves this file (its name goes on the group's `removed` list) and lands in
  the other one under a `single` group with the repo url; sync flag,
  `on_dirty` and hash travel. A target that climbs out of this workspace's
  folder (`--into ../vendor`) is caught: if another registered workspace
  owns that folder you are asked to move into it, otherwise you are warned
  that the code leaves the workspace folder and asked to proceed (`-y`
  proceeds; stored as an absolute path). New workspace first:
  `code-sync init --root ../vendor`, then move.
- `remove`: names/paths, or `--forks` / `--archived` / `--gone` / `--state S`
  / `--verdict V` (combinable; `--owner URL` limits to one owner). Drops the entries; the clone folders
  stay unless `--delete`, which removes only folders that are clean and not
  ahead of upstream. Anything else is skipped whole (entry and folder stay,
  exit code 1). `--forks` / `--archived` also switch the group's
  `include_forks` / `include_archived` off, so `refresh` and a re-`add` do
  not bring them back. Every removed name is remembered in the group's
  `removed` list, so listings skip it until `refresh --removed` offers it
  again. `-n` prints the plan. Each plan line: action, `#no`, name, group,
  nickname, url, then the path (`delete`), `entry only` (`remove`) or the
  reason (`skip`). Without `-y` the plan comes back as a picker with every
  row checked: uncheck what should stay (`space`), `enter`, then a yes/no
  with the count (`Remove 12 repos from the workspace?`, default yes; with
  folders to delete the question says so and defaults to no); `esc` cancels.
  Not a terminal: everything planned goes, folders only with `-y`.
- `sync`: default covers repos with `sync: true`; names or paths select
  explicitly; `--all` includes switched-off repos. Repos are queued in the
  default `list` order (the `no.` column); with `concurrency` workers the
  lines still land as repos finish, the dashboard popup sorts them by `#no`. Every repo it touches
  (clone, pull, fetch; not a skip) also gets its GitHub metadata re-read:
  archived, fork, default branch, last push, description unless custom. One
  request per repo, best effort (60 per hour without a token, so set one for
  big workspaces); `CODE_SYNC_OFFLINE=1` turns it off. After a clone or a pull
  every repo with `submodules = true` (the default) gets `git submodule
  update --init --recursive`, so its submodules sit at the commits the repo
  records; the repo's line says how many moved (`updated; 2 submodules
  updated`). Fetch-only and skipped repos are left alone, the branch did not
  move. A failing submodule update (no access, a gitlink missing from
  `.gitmodules`) is reported as `error` with the message pointing at
  `set --submodules false`; the pull itself stays. `set REPO --submodules false` turns it off per repo. The
  workspace file is saved after every repo, so Ctrl-C keeps progress. Exit
  code 1 when any repo errored.
- `push`: the only command that writes to a remote. Fetches first (skip
  with `--no-fetch`), then plain `git push` for every selected repo whose
  branch is ahead of its upstream and not behind it. Skipped with a reason:
  not cloned, no upstream, behind (sync first), nothing to push. Never
  `--force`, no tags, uncommitted changes stay where they are. Asks per
  repo, after its plan line and the subjects of the commits that would go
  (`Push [alpha] (2 commits)?`); `n` skips that repo, `-y` pushes all without
  asking. Exit code 1 when a push failed.
- `update`: rewrites the global file only when its `version` is older than
  the tool's (comments survive otherwise), rewrites every registered
  workspace file (keys added since, such as `submodules`, appear with their
  defaults), then writes the completion scripts. Safe to rerun.
- `ls` (`list`): the workspace file as a table, file order; no network.
  `--json` gives the same fields as objects. `verdict` is `info`'s
  `active` / `quiet` / `stale` / `archived`, from the last GitHub push
  (`refresh`) or else the local commit date. `local commit` is when HEAD was
  committed, to the minute: read from the clone when there is one (`git log
  -1`, the only git `list` runs), else what `sync` or `add` from a folder
  recorded in the file (`committed_at`); `-` when neither knows.
  `--order commit` sorts by the file's value.
- `set`: `--name` renames a repo (`refresh` matches listed repos by URL, so
  the new name sticks), `--nickname` gives it a second handle, `--group`
  labels it (`set alpha beta gamma --group adobe` takes several repos;
  `--name` and `--nickname` take one), `--description` replaces the GitHub
  text (and keeps it through `refresh`). `""` clears. Text with spaces:
  quote it, `set alpha --nickname "my alpha"`. `--submodules false` stops
  `sync` from running `git submodule update --init --recursive` after this
  repo's clone and pull; `--submodules true` (the default) turns it back on.
  `--sync false` takes a repo out of `sync` without removing it, `--sync true`
  puts it back: the same checkbox the picker after `add --mine` / `refresh`
  sets, and the dashboard's `space`. `--active-days N` / `--quiet-days N`
  give this repo its own thresholds for `info`'s activity verdict (default:
  the settings, 90 / 365). Each changed repo prints one row, `#no  sync
  group  name  nickname  description`, columns as wide as their values.
  Targets are names, or the selectors `remove` has:
  `--forks`, `--archived`, `--gone`, `--state S` (stored state: `error`,
  `diverged`, `behind`, ... repeatable), `--verdict V` (`active`, `quiet`,
  `stale`, `archived`, `unknown`, as `list` shows it; repeatable), all limited
  with `--owner URL`; `set --forks
  --sync false` takes every fork out of `sync` and keeps it listed; `--dry`
  prints the rows it would change and writes nothing (`refresh`
  and `sync` keep the flags current, so a repo archived later is caught by
  the next `set --archived --sync false`).
- `rename OLD NEW`: `set OLD --name NEW` in two words (same output, same
  `set` line in the event log; JSON reports `command: rename`).
- `workspace rename OLD NEW`: renames a global workspace file
  (`workspaces/OLD.toml` to `NEW.toml`, its history file too) and fixes the
  registry and the default. A `--local` workspace is named by its folder.
- **Naming repos** on any command (`sync`, `push`, `status`, `list`,
  `move`, `remove`, `set`, `rename`): a word is looked up as a name first, then as a
  nickname, then as a path, then as a group (every repo with that label:
  `sync adobe`). The dashboard's `/` search also matches nicknames and
  groups.
- `list` (`ls`): workspace name, config file and root, then the repos as a
  table (`no.`, sync yes/no, group, name, nickname, state, tree, last
  synced, path, url; `--full` adds the description) sorted by group then name, ungrouped rows
  last (`--order group|name|nickname|state|synced|path|url|file`, `file` =
  the order in the workspace file; `--desc` reverses, `--asc` is the
  default; `no.` counts after sorting); no git, no network. `--all` (alias
  `--all-workspaces`) covers every registered workspace in one table with the
  workspace as first column, workspaces in registry order and each one's rows
  in `--order`. Words filter: a row stays when any word is part of the
  repo's name, nickname, group or path, with `--all` also of the workspace
  name or id, ignoring case (`list to` finds `tools-code-sync`, `list --all
  story`). No match prints one line, not an error. `--json` gives one
  object, or with `--all` an array with one block per workspace.
- `info`: one repo in depth, the question "is this repo alive?". A target is
  a name, nickname, path, group label (every repo in it), a number (the row
  in the default `list` order) or a URL / `owner/repo`; a URL the file does
  not hold is looked up on GitHub only and marked `not in workspace`. Each
  repo prints a header (name, number, workspace, group) and seven numbered
  sections under `----- N. name -----` dividers, every row numbered
  (`4.2  remote commit`). The numbers are the same for every repo: a row with
  nothing to say prints `-`, it never disappears; the one exception is
  `3.4  error`, shown only when the last sync left an error.
  `1. repo`: no. (the row in the default `list` order, `-` for a URL outside
  the workspace), name, description, nickname, url, ssh_url, path.
  `2. activity`: verdict, thresholds.
  `3. state`: the live `git status` (state; branch, ahead / behind, tree),
  last sync, and the error when the last sync left one.
  `4. commits`: local commit (HEAD: short hash, date and time, age, subject),
  remote commit (the same for the tip of the branch's upstream as of the last
  fetch, so `--fetch` makes it current; `-` without an upstream), first commit
  and age, commits in total / in the last `active_days` / authors.
  `5. structure`: local and remote branch counts, default branch,
  `git submodule status` summed up (`on: 3, 1 not initialized`), flags
  (`archived`, `fork`, else `normal repo`).
  `6. settings`: sync, auth, on_dirty.
  `7. github`: the counts below, or one line saying why there are none
  (`not fetched` with `--local` or another host, the error). A URL outside
  the workspace prints sections 1, 2 and 7.
  An owner URL (`https://github.com/example-corp`, `example-corp/`) prints
  the owner instead, three sections: `1. owner` (url, kind user /
  organization, name, account age, followers, public repos, company,
  location, blog, description), `2. listing` (repos listed, sources, forks,
  archived, the activity split `54 active, 2 quiet, 21 stale, 5 archived`
  with the thresholds, last push) and `3. workspace` (the group following it
  here: recorded repos and how many sync, states, hidden removed names,
  filters, when it was listed, repos listed but neither recorded nor
  removed; or `not in workspace`). `--json` gives `owners` objects.
  The verdict: `active` when the last push is within
  `active_days` (90), `quiet` within `quiet_days` (365), else `stale`;
  `archived` wins. The two numbers come from `[defaults.activity]` in the
  settings, the workspace file, or the repo (`set --active-days`). Unless
  `--local`, GitHub adds stars, forks, watchers, open issues (issues and pull
  requests, GitHub does not split them), releases, contributors, commits on
  the default branch and in the window, created / pushed dates, license: five
  requests per repo, so a token is worth having for a whole group (60 per
  hour without one). `--fetch` runs `git fetch` first. `--json` gives one
  object per repo with `local`, `github` and `activity`.
- `status`: no network unless `--fetch`. Columns: sync flag, name, branch,
  `state` (relation to upstream as git sees it now: up-to-date, ahead,
  behind, diverged; `missing` when the folder is gone, `gone` kept from
  `refresh`), `tree` (clean / dirty now), `commits +/-` (ahead/behind
  upstream: `2/0` = two to push, none to pull), `files` (`+staged
  ~unstaged ?untracked`, or `clean`; a legend line follows the table when
  any repo has some), last sync, hash; `--full` adds the description. `list` shows the
  state and tree stored at the last sync, add or refresh. `--json` prints
  rows for scripts: `state` and `dirty` live, `stored_state` and
  `stored_dirty` from the file.
- `refresh`: single GitHub repos get their metadata re-read (fork, archived,
  default branch, last push, description unless custom); nothing is added or
  removed for them. For listed owners, new repos are added with `sync: false` and offered in a picker
  whose rows show name, kind (`fork`, `archived`, `archived fork`, `-`), day
  of the last push (`pushed_at`) and description (`-y`: enabled and cloned);
  repos no longer listed get state `gone`, nothing is deleted. The output then
  lists every new and gone repo as `new NAME fork 2026-10-30 PATH` before the
  counts, the same under `--dry`. Names on a group's `removed` list are skipped and
  counted; `--removed` puts them into the picker too, also when the group's
  filter now excludes them (`remove --forks` switched `include_forks` off),
  and the ones not picked go back on the list. A fork or archived repo the
  group holds while its filter excludes the kind stays and is updated, not
  marked `gone`. `esc` in the picker cancels the whole
  `refresh` (`cancelled, nothing changed`, exit 1): the file is not written,
  so the same repos are offered again next time. `enter` on nothing keeps
  them all unchecked; `set NAME --sync true` enables one later.

## Dashboard

`code-sync` with no command (or `select`, `tui`). One row per repo, in the
same order as `list` (grouped repos first, by group then name; ungrouped
after). Columns come in the same order as `list` (one shared list in
`config::COLUMNS`): `no.` (the row's number in the default `list` order, the
one `info` / `set` / `sync` take, so it stays put when you re-sort with `C`),
sync flag, group, name, nickname, then the git-only
branch, ahead/behind, local changes (`+staged ~unstaged ?untracked`),
commit, `on_dirty`, then state, verdict (`active` / `quiet` / `stale` /
`archived` as `info` judges it, from the last GitHub push or else the local
HEAD date, with the repo's or the workspace's thresholds), tree, last synced and local commit (when
HEAD was committed, to the minute: from the clone's `git status` pass, else the
file's value from the last sync). `path`, `url` and
`description` are off until you turn them on with `C`.

| key | action |
|---|---|
| `↑` `↓` | move; `pgup` / `pgdn` ten rows, `home` / `end` first / last row (the same in every popup list and scroll) |
| `space` | toggle sync for this repo (saved at once) |
| `a` / `n` | all on / all off (visible rows) |
| `/` | filter by name, nickname, group, owner URL, description; `enter` keeps, `esc` clears |
| `:` | jump to a row by its `no.`: the cursor follows the digits as you type them (a number no visible row has leaves it); `enter` stays there, `esc` returns to the row you were on |
| `I` | owner popup: the current repo's GitHub user / organization, the same rows as `code-sync info <owner URL>` (account, listing counts and activity split, the group here); GitHub lands on a thread |
| `enter` / `i` | detail popup: the same header, numbered sections and rows as `code-sync info` (`1. repo` to `7. github`); `up` / `down` scroll. Clone facts are read once when it opens; GitHub is fetched on a thread (`loading...` under `7. github` until it lands, the reason when it fails). `d` cycle on_dirty, `u` cycle auth, `m` toggle submodules, `o` open folder, `e` edit |
| `e` | edit popup: group, name, nickname, branch, path, url, description. `enter` starts typing (`left`/`right`, `ctrl+left`/`ctrl+right` by word, `home`/`end`, `delete`), `enter` saves, `esc` cancels. Same rules as `set` (empty clears group / nickname / branch / description, name stays); `path` goes through `move` (folder renamed on disk), `url` must be `host/owner/repo` |
| `s` / `S` | sync selected / sync all; while a sync runs they reopen the progress popup (`esc` only hides it, `p` brings it back) |
| `f` | fetch-only run |
| `P` | push selected repos that are ahead of upstream (same rules as `push`) |
| `t` | re-list GitHub groups (new repos appear unchecked) |
| `p` | progress popup, one line per finished repo (`#no`, name, state, hash, message): `left` / `right` (or `a` `u` `x` `k`) pick the filter tab: all, updated, failed, skipped; `up` / `down`, `pgup` / `pgdn`, `home` / `end` scroll the lines (the tail follows a running sync until you scroll up; `end` follows again); `c` changelog of new commits |
| `H` | history of runs |
| `w` | workspaces: `enter` switch, `d` set default |
| `o` | settings: sync_mode, on_dirty, concurrency, auth, format, dry_run |
| `C` | columns: first row cycles the sort order (`left`/`right`, same choices as `list --order`), the others toggle a column with `space`; `u`/`d` move a column, `r` back to the defaults. Saved per workspace under `[tui]` |
| `?` / `h` | help popup with every key (`up`/`down` scroll) |
| `q` | quit (a running sync keeps going until its current repos finish) |

A dirty repo without a stored answer pauses only that repo and opens a
prompt: `f` fetch only, `s` stash/pull/pop, `k` skip.

## Configuration

Two kinds of file, TOML by default. JSON works too (`init --format json`,
or `defaults.format` in the global file); the extension decides and a file
is written back in the format it was read from. The global file is yours
(comments survive because the tool rewrites it only on `init`, `workspace
default`, the dashboard's format switch and an `update` to a newer schema); workspace files are the tool's
(rewritten after every synced repo).

Precedence, highest first: command-line flags, workspace file, global
defaults, built-in defaults.

### Global: `~/.config/code-sync/settings.toml`

`$XDG_CONFIG_HOME/code-sync/` when set. `settings.json` is accepted too.

```toml
version = 1
workspaces = ["/home/me/.config/code-sync/workspaces/src.toml", "/home/me/oss/code-sync.toml"]
default_workspace = "/home/me/.config/code-sync/workspaces/src.toml"   # preselected in the picker when cwd is outside every workspace tree; taken as is by scripts

[defaults]
format = "toml"               # format of new workspace files
auth = "https"                # or "ssh"
structure = "{owner}/{kind}/{repo}"  # clone path; {host} {owner} {repo} {kind} = archived | forks | nothing
concurrency = 4               # 1..32
sync_mode = "pull"            # "pull": fast-forward clean repos; "fetch": never move a branch
on_dirty = "fetch"            # default answer for dirty repos: fetch | stash | skip

[defaults.clone]
depth = 0                     # 0 = full clone

[defaults.filters]
include_archived = false
include_forks = false

[defaults.activity]           # `info`: active when pushed within active_days, quiet within quiet_days, else stale
active_days = 90              # also the window of the recent-commit count
quiet_days = 365

[ids]                         # short ids, handed out once; `workspace renumber` redoes them
"/home/me/.config/code-sync/workspaces/src.toml" = "s1"
"/home/me/oss/code-sync.toml" = "o1"
```

### Workspace: `~/.config/code-sync/workspaces/<name>.toml` or `./code-sync.toml`

Every command without `-c`/`-w` walks up from the current directory to the
nearest `code-sync.toml` / `code-sync.json` (`init --local`), else uses the
default workspace. `root` is where the repo paths start: `"."` for a local
file, the folder's absolute path for a global one. Top-level `auth`,
`structure`, `concurrency`, `sync_mode`, `on_dirty`, `clone`, `filters`
override the global defaults for this workspace. `log = "PATH"` moves the
event log (relative to the file's folder, or absolute; `""` turns it off;
unset: `<name>.log` next to the file). This key is read from the workspace
file only, not from the global defaults. A `[tui]` table
(`order = "name"`, `columns = ["name", "state", ...]`) appears once the
dashboard's `C` popup was used. Same keys in JSON:

```json
{
  "version": 1,
  "root": "/home/me/src",
  "sync_mode": "pull",
  "last_synced": "2026-10-10T14:05:12Z",
  "groups": [
    {
      "url": "https://github.com/example-corp",
      "kind": "github-user",
      "listed_at": "2026-10-10T14:00:00Z",
      "filters": { "include_archived": false, "include_forks": false },
      "repos": [
        {
          "name": "procs",
          "url": "https://github.com/example-corp/procs",
          "ssh_url": "git@github.com:example-corp/procs.git",
          "sync": true,
          "on_dirty": "fetch",
          "submodules": true,
          "path": "example-corp/procs",
          "nickname": "procs",
          "group": "tools",
          "description_custom": true,
          "default_branch": "main",
          "pushed_at": "2026-10-09T22:11:00Z",
          "updated_at": "2026-10-10T14:05:12Z",
          "update_hash": "1fa8ee6c…",
          "committed_at": "2026-10-09T18:20:00+02:00",
          "state": "up-to-date",
          "description": { "short": "Process state monitor", "long": "" }
        }
      ]
    },
    { "url": "https://github.com/someone/single-repo", "kind": "single", "repos": [] },
    { "url": "/home/me/old-clones", "kind": "dir", "repos": [] }
  ]
}
```

Group `kind`: `github-user`, `github-org`, `github-mine`, `single`, `dir`.
Only the `github-*` kinds are re-listed by `refresh`. A group's `removed =
["name", ...]` (written by `remove`, omitted when empty) keeps those repos
out of every listing until `refresh --removed`. `path` is relative to
`root` and is the repo's unique key; `auth` and `on_dirty` per repo override
the workspace. `submodules` (default `true`) makes `sync` run `git submodule
update --init --recursive` after the repo is cloned or pulled; it is always
written, so a file from before the key gets `submodules = true` on its next
save (`sync`, `set`, `update`). `activity = { active_days = 30, quiet_days = 180 }`
(written by `set --active-days` / `--quiet-days`, omitted otherwise) gives
one repo its own `info` thresholds. `nickname` and `group` are yours; `description_custom` marks a description
set by hand (`refresh` keeps it). Optional fields (`error`, undecided `on_dirty`, empty
`description`) are omitted, so the TOML form has the same keys.

`code-sync.history.json` next to the workspace file keeps the last 50 runs.

### Event log: `<name>.log` next to the workspace file

Every change is one line, UTC time first, then the kind and what happened:
`init`, `add` (new repos and the targets given), `move` (or `move-out` /
`move-in`, one line in each workspace), `remove` (folder deleted or kept),
`set` (field, old and new value), `sync` and `push` (counts and duration),
`refresh` (new and gone), `workspace` (made the default, renamed, log file
changed). The dashboard's moves, removes, syncs and pushes land there too;
its sync-flag toggles and column settings do not. `code-sync log` shows the
path and the last 20 lines (`-n 50`, `-n 0` for all), `log --path` the path
alone, `log --set PATH` stores another file in the workspace file (`""`
off, `default` back). `code-sync -c` lists the file; `workspace rename`
moves it. Append-only, no rotation: a year of daily use is a few hundred KB.
A local workspace writes `code-sync.log` into the folder: add it to
`.gitignore` with the history file.
Add it to `.gitignore` if the workspace file is committed.

### Repo states

Two axes per repo. `state` is the relation to upstream (table below);
`tree` is the working tree, `clean` or `dirty` (uncommitted changes:
staged, unstaged or untracked), handled per `on_dirty` and never moving the
branch. A repo can be `ahead` and `dirty` at once. `list` shows both as
stored at the last `sync`, `add` or `refresh` (`-` before the first);
`status` recomputes both from the working tree.

| state | meaning |
|---|---|
| `new` | in the file, not cloned yet |
| `up-to-date` | after sync, HEAD equals upstream |
| `ahead` | level with upstream, local commits not pushed yet (`push` sends them) |
| `behind` | upstream is ahead and the branch was left alone (fetch mode, `--fetch-only`, dirty + fetch, or `refresh` saw a newer `pushed_at`); files from before 2026-10 say `needs-update`, read as `behind` |
| `diverged` | local and upstream both moved; fast-forward refused |
| `missing` | path in the file but not on disk (next sync clones) |
| `gone` | no longer listed at the owner (after `refresh`); nothing deleted |
| `error` | git or network failed; last stderr line in `error` |

### Dirty repos: `on_dirty`

| value | what `sync` does |
|---|---|
| `fetch` (default) | `git fetch --prune` only; branch and changes untouched; state `behind` when upstream moved, else `ahead` / `up-to-date`; tree `dirty` |
| `stash` | `git stash push -u`, `git pull --ff-only`, `git stash pop`; a pop conflict keeps the stash and sets `error` |
| `skip` | no git command; state as last recorded, tree `dirty` |

Nothing ever resets, cleans or force-pulls.

## Tokens

Looked up, never stored: `$GITHUB_TOKEN`, then `$GH_TOKEN`, then `gh auth
token` when `gh` is installed. Without a token public owners still work (60
requests/hour); `add --mine` refuses and prints this order.

## Development

```bash
just check      # fmt --check, clippy -D warnings, cargo test (54 tests, no network)
just smoke      # end to end against a throwaway bare remote and an isolated HOME
just test-completions   # bash, zsh and fish completion in Docker (docker/completions/cases.txt)
just snapshot   # prints the dashboard, settings and detail popups as text
just demo       # records docs/assets/features/*.png and docs/assets/demo.gif in Docker (docker/demo/); just features [scene...] retakes pictures only
just --list     # build, release, install (cargo install + code-sync update), release-static (musl), release-aarch64 (cross)
```

Without `just`: `cargo test`, `cargo clippy --all-targets`.

`rust-toolchain.toml` pins the toolchain (stable 1.100.0 with `rustfmt` and
`clippy`), so `cargo fmt --check` and `clippy -D warnings` mean the same on
every machine; rustup installs it on first use. Bump the pin with the next
stable once `just check` passes on it.

See `docs/ARCHITECTURE.md`. Worked examples: `docs/USAGE.md`; common
questions: `docs/FAQ.md`; every feature with its picture: `docs/FEATURES.md`.
