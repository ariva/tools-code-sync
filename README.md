# code-sync

Keep a set of git repositories cloned and up to date.

Point it at a GitHub user or organisation, a single repository, your own
account, or a folder of existing clones. It records every repository in a
workspace file, clones what is missing, and from then on `code-sync sync`
fast-forwards clean clones and fetches the rest. A terminal dashboard shows
every repo with its branch, ahead/behind counts, local changes, last sync
time and commit, and lets you turn repos on and off.

Local changes are never overwritten. The first time a dirty repo is met you
are asked how to handle it (fetch only, stash/pull/pop, or skip); the answer
is stored for that repo. The default is fetch only.

`csync` is the same program under a shorter name.

## Install

```bash
cargo install tool-code-sync        # installs code-sync and csync
```

Needs `git` on PATH. `gh` is optional (see Tokens).

## Quick start

```bash
mkdir ~/src/ariva && cd ~/src/ariva
code-sync init https://github.com/ariva --global --default   # list, write code-sync.json, offer to clone
code-sync                                                    # dashboard
code-sync sync                                               # later: get the latest code
code-sync status                                             # no network: branch, ahead/behind, changes
```

Other entry points:

```bash
code-sync init https://github.com/octocat/Hello-World   # one repo
code-sync init --mine                                   # your repos and orgs (token needed, picker for orgs)
code-sync init --dir ~/old-clones --depth 2             # import existing clones (origin remote required)
code-sync init ../tools-foo                             # import one existing clone (--dir works too)
code-sync add git@github.com:ariva/tools-psm.git        # later: add a repo, an owner, or a local path
code-sync add ../tools-bar ~/old-clones --depth 2       # to the workspace found from cwd (-w / -C to pick one)
```

## Commands

```
code-sync                                     dashboard (TUI) in the current workspace
code-sync init <url> [--global [--default]] [--root DIR] [--auth https|ssh]
                     [--format json|toml] [--include-archived] [--include-forks] [-y]
code-sync init --mine [...]                   own repos + orgs via token
code-sync init --dir <folder> [--depth N]     import existing clones (folder of clones, or one clone)
code-sync add <url|path>... [--depth N] [--include-archived] [--include-forks] [-y]
                                              add to the current workspace; same targets as init
code-sync sync [NAME|PATH...] [--all] [--fetch-only] [--pull] [-n] [-c N] [--refresh] [-y]
code-sync status [NAME...] [--fetch] [--uncommitted] [--behind]
code-sync refresh [-y]                        re-list GitHub groups: new repos, gone repos
code-sync select | tui                        dashboard
code-sync workspace list | default [PATH|NAME] | default --clear
code-sync history [-n N]                      last sync runs
```

Global flags on every command: `-C/--config FILE` (use this workspace file),
`-w/--workspace PATH|NAME` (a registered workspace), `-v` (echo git
commands), `-q`, `--json`.

- `init <url>`: one path segment is an owner (org tried first, then user);
  two segments or `git@host:o/r.git` is a single repo. Known repos keep their
  fields; a single repo later covered by its owner's listing is folded into
  that group. Archived repos and forks are listed only with the flags.
  Without `-y` on a terminal it asks before cloning; non-interactive runs
  clone. `git@` / `ssh://` URLs set `auth: ssh` for that repo. A local path
  is imported like `--dir`.
- `add <url|path>...`: the same targets, into an existing workspace (found
  via `-C`, `-w`, walking up from cwd, or the default workspace). It writes
  nothing else; no workspace found is an error. A clone outside the
  workspace root is stored with an absolute path.
- `sync`: default covers repos with `sync: true`; names or paths select
  explicitly; `--all` includes switched-off repos. `-n` prints the plan
  (`clone`, `pull`, `fetch`, `stash`, `ask`, `skip` with a reason). The
  workspace file is saved after every repo, so Ctrl-C keeps progress. Exit
  code 1 when any repo errored.
- `status`: no network unless `--fetch`. `--json` prints rows for scripts.
- `refresh`: new repos are added with `sync: false` and offered in a picker
  (`-y`: enabled and cloned); repos no longer listed get state `gone`,
  nothing is deleted.

## Dashboard

`code-sync` with no command (or `select`, `tui`). One row per repo:
sync flag, name, state, branch, ahead/behind, local changes
(`+staged ~unstaged ?untracked`), last sync, commit, `on_dirty`, description.

| key | action |
|---|---|
| `↑` `↓` | move |
| `space` | toggle sync for this repo (saved at once) |
| `a` / `n` | all on / all off (visible rows) |
| `/` | filter by name, owner URL, description; `enter` keeps, `esc` clears |
| `enter` | detail popup: `d` cycle on_dirty, `u` cycle auth, `o` open folder |
| `s` / `S` | sync selected / sync all |
| `f` | fetch-only run |
| `t` | re-list GitHub groups (new repos appear unchecked) |
| `p` | progress popup: `a` all, `u` updated, `x` failed, `k` skipped, `c` changelog of new commits |
| `h` | history of runs |
| `w` | workspaces: `enter` switch, `d` set default |
| `e` | settings: sync_mode, on_dirty, concurrency, auth, format, dry_run |
| `q` | quit (a running sync keeps going until its current repos finish) |

A dirty repo without a stored answer pauses only that repo and opens a
prompt: `f` fetch only, `s` stash/pull/pop, `k` skip.

## Configuration

Two files. Both may be JSON or TOML; the extension decides and a file is
written back in the format it was read from. Rule of thumb: the global file
is yours (TOML by default, comments survive because the tool rewrites it only
on `init --global` and `workspace default`); the workspace file is the tool's
(JSON by default, rewritten after every synced repo, `jq`-friendly).

Precedence, highest first: command-line flags, workspace file, global
defaults, built-in defaults.

### Global: `~/.config/code-sync/settings.toml`

`$XDG_CONFIG_HOME/code-sync/` when set. `settings.json` is accepted too.

```toml
version = 1
workspaces = ["/home/me/src/ariva", "/home/me/src/oss"]
default_workspace = "/home/me/src/ariva"      # used when cwd is outside every workspace

[defaults]
format = "json"               # format of new workspace files
auth = "https"                # or "ssh"
structure = "{owner}/{repo}"  # clone path; placeholders {host} {owner} {repo}
concurrency = 4               # 1..32
sync_mode = "pull"            # "pull": fast-forward clean repos; "fetch": never move a branch
on_dirty = "fetch"            # default answer for dirty repos: fetch | stash | skip

[defaults.clone]
depth = 0                     # 0 = full clone
submodules = false

[defaults.filters]
include_archived = false
include_forks = false
```

### Workspace: `code-sync.json`

The marker file. Every command without `-C`/`-w` walks up from the current
directory to the nearest `code-sync.json` or `code-sync.toml`. Top-level
`auth`, `structure`, `concurrency`, `sync_mode`, `on_dirty`, `clone`,
`filters` override the global defaults for this workspace.

```json
{
  "version": 1,
  "root": ".",
  "sync_mode": "pull",
  "last_synced": "2026-10-10T14:05:12Z",
  "groups": [
    {
      "url": "https://github.com/ariva",
      "kind": "github-user",
      "listed_at": "2026-10-10T14:00:00Z",
      "filters": { "include_archived": false, "include_forks": false },
      "repos": [
        {
          "name": "tools-procs",
          "url": "https://github.com/ariva/tools-procs",
          "ssh_url": "git@github.com:ariva/tools-procs.git",
          "sync": true,
          "on_dirty": "fetch",
          "path": "ariva/tools-procs",
          "default_branch": "main",
          "pushed_at": "2026-10-09T22:11:00Z",
          "updated_at": "2026-10-10T14:05:12Z",
          "update_hash": "1fa8ee6c…",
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
Only the `github-*` kinds are re-listed by `refresh`. `path` is relative to
`root` and is the repo's unique key; `auth` and `on_dirty` per repo override
the workspace. Optional fields (`error`, undecided `on_dirty`, empty
`description`) are omitted, so the TOML form has the same keys.

`code-sync.history.json` next to the workspace file keeps the last 50 runs.
Add it to `.gitignore` if the workspace file is committed.

### Repo states

| state | meaning |
|---|---|
| `new` | in the file, not cloned yet |
| `up-to-date` | after sync, HEAD equals upstream |
| `needs-update` | upstream is ahead and the branch was left alone (fetch mode, `--fetch-only`, dirty + fetch, or `refresh` saw a newer `pushed_at`) |
| `dirty` | local changes; handled per `on_dirty`, branch not moved |
| `diverged` | local and upstream both moved; fast-forward refused |
| `missing` | path in the file but not on disk (next sync clones) |
| `gone` | no longer listed at the owner (after `refresh`); nothing deleted |
| `error` | git or network failed; last stderr line in `error` |

### Dirty repos: `on_dirty`

| value | what `sync` does |
|---|---|
| `fetch` (default) | `git fetch --prune` only; branch and changes untouched; state `dirty`, or `needs-update` when upstream is ahead |
| `stash` | `git stash push -u`, `git pull --ff-only`, `git stash pop`; a pop conflict keeps the stash and sets `error` |
| `skip` | no git command; state `dirty` |

Nothing ever resets, cleans or force-pulls.

## Tokens

Looked up, never stored: `$GITHUB_TOKEN`, then `$GH_TOKEN`, then `gh auth
token` when `gh` is installed. Without a token public owners still work (60
requests/hour); `init --mine` refuses and prints this order.

## Development

```bash
just check      # fmt --check, clippy -D warnings, cargo test (19 tests, no network)
just smoke      # end to end against a throwaway bare remote and an isolated HOME
just snapshot   # prints the dashboard, settings and detail popups as text
just --list     # build, release, install, release-static (musl), release-aarch64 (cross)
```

Without `just`: `cargo test`, `cargo clippy --all-targets`.

See `docs/ARCHITECTURE.md`.
