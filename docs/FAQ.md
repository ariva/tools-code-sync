# code-sync FAQ

Questions and the command that answers each. The "More" column links to
the part of the [README](../README.md) or [USAGE.md](USAGE.md) that
explains it.

The same list is built into the tool: `code-sync faq` prints it,
`code-sync faq token` shows only the rows containing "token"
(case-insensitive, every word given must match), and `code-sync faq 2.3`
picks one row by number. The tool reads this file at build time, so the
two can never disagree: edit the tables here and rebuild.

## 1. Setting up

| # | Question | Answer | More |
|---|---|---|---|
| 1.1 | Where is my config? | `code-sync -C` (= `config`) prints every path: `~/.config/code-sync/settings.toml` (global), `~/.config/code-sync/workspaces/<folder>.toml` (one per workspace), the current one and its history; `$XDG_CONFIG_HOME` moves the dir; `init --local` keeps `code-sync.toml` in the folder; `code-sync workspace list` shows every file | [configuration](../README.md#configuration) |
| 1.2 | GitHub says 64 repos, `add` recorded 50. Where are the rest? | forks and archived repos are skipped by default: `add <owner> --include-forks --include-archived`; they land in `<owner>/forks/` and `<owner>/archived/` | [set up](USAGE.md#set-up-and-fill-a-workspace) |
| 1.3 | What does `add --mine` need? | a token: `$GITHUB_TOKEN`, then `$GH_TOKEN`, then `gh auth token`; public owners work without one (60 requests/hour) | [tokens](../README.md#tokens) |
| 1.4 | Two folders with the same name? | the second `init` becomes `<name>-2.toml`; `init --name other` picks a name; `-w NAME` matches the file stem | [set up](USAGE.md#set-up-and-fill-a-workspace) |
| 1.5 | Is there a repo limit? | no; listings are paged (100 per request, every page followed); the `50` in the files is the history cap | [configuration](../README.md#configuration) |
| 1.6 | JSON instead of TOML? | `init --format json`, or `defaults.format = "json"` in the global file; a file is written back in the format it was read from | [configuration](../README.md#configuration) |
| 1.7 | How do I clone one repo into an exact folder? | `code-sync add https://github.com/o/r --structure tools/r` | [set up](USAGE.md#set-up-and-fill-a-workspace) |

## 2. Daily

| # | Question | Answer | More |
|---|---|---|---|
| 2.1 | Will `sync` ever overwrite my changes? | no; clean repos are fast-forwarded, dirty repos follow `on_dirty` (`fetch` default, `stash`, `skip`); nothing resets, cleans, force-pulls or force-pushes; diverged branches are reported | [dirty repos](../README.md#dirty-repos-on_dirty) |
| 2.2 | What would `sync` do, without doing it? | `code-sync --dry sync` (plan: clone / pull / fetch / stash / ask / skip with a reason) | [daily](USAGE.md#daily) |
| 2.3 | `sync -n` stopped working. | `-n` / `--dry-run` became one global `--dry` before the command: `code-sync --dry sync`, `--dry push`, `--dry remove`, `--dry move`, `--dry add`, `--dry refresh` | [daily](USAGE.md#daily) |
| 2.4 | Which repos have local changes, or are behind? | `code-sync status --uncommitted`, `code-sync status --behind` (`--fetch` first for fresh counts) | [daily](USAGE.md#daily) |
| 2.5 | Which command touches a remote? | only `push` (plain `git push`, no force, no tags); everything else reads: `fetch`, `clone`, `pull --ff-only`, GitHub listings | [commands](../README.md#commands) |
| 2.6 | How do I push what I committed? | `code-sync push` (repos ahead of upstream, asks first; `--dry` to see the list) | [daily](USAGE.md#daily) |
| 2.7 | I removed repos, will `refresh` add them back? | no; removed names stay on the group's `removed` list; `refresh --removed` offers them again; `remove --forks` / `--archived` also switch the group filter off | [remove repos](USAGE.md#remove-repos) |
| 2.8 | How do I sync one repo, or a group of them? | `code-sync sync alpha` (name, nickname or path); `code-sync set alpha beta --group lab`, then `code-sync sync lab` | [names and groups](USAGE.md#names-nicknames-groups-descriptions) |
| 2.9 | Which keys does the dashboard have? | `?` or `h` inside it; `code-sync` alone opens it | [dashboard](../README.md#dashboard) |
| 2.10 | What did the last runs do? | `code-sync history` (`-n 5` for five; `H` in the dashboard) | [daily](USAGE.md#daily) |

## 3. Moving and removing

| # | Question | Answer | More |
|---|---|---|---|
| 3.1 | How do I move repos to another folder? | `code-sync move NAMES... --into DIR` (keeps folder names) or `move NAME --to PATH` (exact); `--into-workspace NAME` moves them into another registered workspace | [move repos](USAGE.md#move-repos) |
| 3.2 | How do I move a repo from one workspace to another? | from inside the destination folder `code-sync move alpha --into .` (alpha is found in the other workspace, the question names both); explicit: `code-sync move alpha --into-workspace vendor --into tools` (`--into` / `--to` relative to the other root; the entry moves with its folder, the source keeps the name on its `removed` list so `refresh` does not re-add it); a path that lands inside another workspace's root offers that workspace by itself | [into another workspace](USAGE.md#3-into-another-workspace-explicit) |
| 3.3 | Can `move` go to another disk? | no; it is one `rename` call, so the target must be on the same filesystem; otherwise it errors and nothing changes; clone there instead | [move repos](USAGE.md#move-repos) |
| 3.4 | How do I drop a repo but keep the clone? | `code-sync remove NAME` (the folder stays; `--delete` removes clean folders that are not ahead) | [remove repos](USAGE.md#remove-repos) |
| 3.5 | How do I rename a repo, or give it a short handle? | `code-sync set old --name new`, `code-sync set alpha --nickname "main app"` (`""` clears; `refresh` matches by URL, so the name survives) | [names and groups](USAGE.md#names-nicknames-groups-descriptions) |
| 3.6 | How do I rename a workspace? | `code-sync workspace rename OLD NEW` (file, history and registry follow) | [names and groups](USAGE.md#names-nicknames-groups-descriptions) |

## 4. Options and scripting

| # | Question | Answer | More |
|---|---|---|---|
| 4.1 | Can I script it? | `--json` before any command: one document with a fixed envelope (version, command, options, workspace, timing) and the command's `data`; errors come in the same shape with `error` set | [scripting](USAGE.md#scripting) |
| 4.2 | How do I sort or narrow the list? | `code-sync list --order synced --desc` (columns: group name nickname state synced path url file; `--full` adds the description); `list to` keeps rows whose name, nickname, group or path contains `to` | [daily](USAGE.md#daily) |
| 4.3 | How do I see every repo across the workspaces? | `code-sync list --all` (one table, workspace first; `-l --all`); `-l --all story` keeps rows whose workspace or repo contains the word; `code-sync workspace list` for the workspaces themselves | [daily](USAGE.md#daily) |
| 4.4 | Which workspace does a command use, and how do I pick another? | the one whose folder you are in (local `code-sync.toml` by walking up, else the registered root around you, deepest first), else the default; `workspace list` marks it `>`; `-w NAME`, `-w ID` (`workspace list` shows ids like `s1`) or `-C FILE` before the command picks another: `code-sync -w s1 -l` | [commands](../README.md#commands) |
| 4.5 | How do I see the git commands it runs? | `-v` (`-vv` for more), `-q` for errors only | [commands](../README.md#commands) |
| 4.6 | Is there a short form of the commands? | `-i` init, `-a` add, `-m` move, `-s` sync, `-p` push, `-l` list, `-S` status, `-r` refresh, `-H` history, `-u` update, `-f` faq; bare `-w` is `workspace`, with `-l` list, `-d` / `-a` default (activate), `-r` rename: `code-sync -w -a s1` | [commands](../README.md#commands) |

## 5. Housekeeping

| # | Question | Answer | More |
|---|---|---|---|
| 5.1 | Completions do not show up. | `code-sync update` writes scripts for `code-sync` and `csync` into the shell's user directory; zsh needs `fpath=(~/.zfunc $fpath)` before `compinit`; open a new shell; another shell: `code-sync completions bash\|zsh\|fish > <file>` | [after an install](USAGE.md#after-an-install-or-upgrade) |
| 5.2 | I upgraded; what now? | `code-sync update` (files to the current schema, completions for `$SHELL`; `just install` runs it) | [after an install](USAGE.md#after-an-install-or-upgrade) |
| 5.3 | Which workspace is the default, and how do I switch? | `code-sync workspace default` (shows), `workspace activate NAME` (sets; `switch`, `default NAME`, `-w -a NAME`, `-w -d NAME` are the same; the id `s1` works too), `--clear`; bare `code-sync -w` lists them all with ids | [commands](../README.md#commands) |
| 5.4 | Where are the sync runs kept? | `<workspace>.history.json` next to the workspace file, newest first, last 50 runs (local file: `code-sync.history.json`, add it to `.gitignore`) | [configuration](../README.md#configuration) |
| 5.5 | Which version is this? | `code-sync --version`; `--json` on any command also prints version, build date and commit | [commands](../README.md#commands) |
