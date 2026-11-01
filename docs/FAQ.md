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
| 1.1 | Where is my config? | `code-sync -c` (= `config`) prints them: `settings /home/me/.config/code-sync/settings.toml`, `workspaces .../code-sync/workspaces`, `workspace .../workspaces/lab.toml (current: lab)`, its `history` and `log`, `default`; `$XDG_CONFIG_HOME` moves the dir; `init --local` keeps `code-sync.toml` in the folder; `code-sync workspace list` shows every registered file | [configuration](../README.md#configuration) |
| 1.2 | GitHub says 64 repos, `add` recorded 50. Where are the rest? | forks and archived repos are skipped by default: `code-sync add https://github.com/example-corp --include-forks --include-archived`; they land in `example-corp/forks/<repo>` and `example-corp/archived/<repo>` (`{kind}` in `structure`); `code-sync --dry add ...` lists `add NAME PATH` first, no clone | [set up](USAGE.md#set-up-and-fill-a-workspace) |
| 1.3 | What does `add --mine` need? | a token: `export GITHUB_TOKEN=ghp_...` (or `GH_TOKEN`, or `gh auth login` once: `gh auth token` is read), then `code-sync add --mine`; public owners need none: `code-sync add https://github.com/example-corp` (60 requests/hour) | [tokens](../README.md#tokens) |
| 1.4 | Two folders with the same name? | `cd ~/work/lab && code-sync init` makes `workspaces/lab.toml`; a later `cd ~/oss/lab && code-sync init` makes `lab-2.toml`; `code-sync init --name oss-lab` picks the name; `-w lab-2` or its id (`-w l2`) selects it | [set up](USAGE.md#set-up-and-fill-a-workspace) |
| 1.5 | Is there a repo limit? | no; listings are paged (100 per request, every page followed); the `50` in the files is the history cap (`<workspace>.history.json` keeps the last 50 runs) | [configuration](../README.md#configuration) |
| 1.6 | JSON instead of TOML? | `code-sync init --format json` writes `workspaces/lab.json`; for every new workspace put `format = "json"` under `[defaults]` in `settings.toml`; a file is written back in the format it was read from | [configuration](../README.md#configuration) |
| 1.7 | How do I clone one repo into an exact folder? | `code-sync add https://github.com/example-corp/tool --structure tools/tool` clones to `<root>/tools/tool`; for an owner use placeholders: `--structure "{owner}/{repo}"` (`{host}`, `{kind}` too) | [set up](USAGE.md#set-up-and-fill-a-workspace) |

## 2. Daily

| # | Question | Answer | More |
|---|---|---|---|
| 2.1 | Will `sync` ever overwrite my changes? | no; clean repos are fast-forwarded, dirty repos follow `on_dirty` (`fetch` default, `stash`, `skip`); nothing resets, cleans, force-pulls or force-pushes; diverged branches are reported; see the plan first: `code-sync --dry sync` prints `pull alpha clean`, `fetch beta dirty, fetch only`, `skip gamma dirty, skip` | [dirty repos](../README.md#dirty-repos-on_dirty) |
| 2.2 | What would `sync` do, without doing it? | `code-sync --dry sync` (or `--dry sync alpha`): one line per repo, `clone` / `pull` / `fetch` / `stash` / `ask` / `skip` and the reason, e.g. `pull alpha clean`, `ask beta dirty, on_dirty undecided`; nothing runs, nothing asks | [daily](USAGE.md#daily) |
| 2.3 | `sync -n` stopped working. | `-n` / `--dry-run` became one global `--dry` before the command: `code-sync --dry sync`, `code-sync --dry push`, `--dry remove alpha`, `--dry move alpha vendor`, `--dry add ./clone`, `--dry refresh` | [daily](USAGE.md#daily) |
| 2.4 | Which repos have local changes, or are behind? | `code-sync status --uncommitted` (rows with `tree dirty`), `code-sync status --behind` (rows with `state behind`; `--fetch` first for fresh counts: `code-sync status --fetch --behind`); `state` is the relation to upstream (up-to-date, ahead, behind, diverged), `tree` clean or dirty; `status` shows them live, `list` as stored at the last sync | [daily](USAGE.md#daily) |
| 2.5 | Which command touches a remote? | only `code-sync push` (plain `git push`, no force, no tags), and only after you commit and confirm: `cd alpha && git commit -am fix`, then `code-sync --dry push` (shows `push alpha +1`), then `code-sync push` (per repo: `push alpha +1`, the commit subjects, `Push [alpha] (1 commits)? (Y/n)`; `-y` pushes all without asking; `push alpha` for one repo); everything else reads: `fetch`, `clone`, `pull --ff-only`, GitHub listings | [commands](../README.md#commands) |
| 2.6 | How do I push what I committed? | `code-sync push` goes through the repos in state `ahead` one by one: plan line, the commits (`git log @{u}..HEAD`), `Push [alpha] (2 commits)? (Y/n)`; `n` skips that repo, `-y` pushes all; `code-sync push alpha beta` only those; `--dry` lists what would go; `status` shows `ahead` and the `commits +/-` count; `P` in the dashboard | [daily](USAGE.md#daily) |
| 2.7 | I removed repos, will `refresh` add them back? | no; `code-sync remove alpha` puts `alpha` on the group's `removed` list and `code-sync refresh` leaves it out; `code-sync refresh --removed` offers it in the picker again (the ones you do not pick stay removed); `code-sync remove --forks` / `--archived` also switch the group filter off (`include_forks = false`) | [remove repos](USAGE.md#remove-repos) |
| 2.8 | How do I sync one repo, or a group of them? | `code-sync sync alpha` (name), `code-sync sync "main app"` (nickname), `code-sync sync tools/alpha` (path); a group: `code-sync set alpha beta --group lab`, then `code-sync sync lab` | [names and groups](USAGE.md#names-nicknames-groups-descriptions) |
| 2.9 | Which keys does the dashboard have? | `code-sync` (or `code-sync tui`) opens it, `?` or `h` inside lists every key, `q` quits; the footer shows the keys of the current screen | [dashboard](../README.md#dashboard) |
| 2.10 | What did the last runs do, and what changed when? | `code-sync history -n 5`: one row per sync run (`started ms total updated failed skipped cloned`; `H` in the dashboard); `code-sync log -n 20`: every change as one line, e.g. `2026-10-19T00:48:05Z add 2 new: alpha, beta (.)`, then `move-in`, `set`, `sync 7 repos: 2 updated, ...` | [daily](USAGE.md#daily) |
| 2.11 | Does `sync` update git submodules? | yes, by default: after a clone or a pull every repo runs `git submodule update --init --recursive`, so submodules sit at the commits the repo records, and the repo's sync line counts the moved ones (`updated; 2 submodules updated`); fetch-only and skipped repos are left alone; `code-sync set alpha --submodules false` turns it off for one repo (`true` back on, `m` in the dashboard's detail popup); the key `submodules = true` appears in the workspace file on the next save | [sync](../README.md#commands) |

## 3. Moving, removing and renaming

| # | Question | Answer | More |
|---|---|---|---|
| 3.1 | How do I move repos to another folder? | `code-sync move alpha beta vendor` (= `--into vendor`: folders become `vendor/alpha`, `vendor/beta`, entries follow), `code-sync move alpha --to tools/alpha` (exact path, one repo); `code-sync --dry move alpha vendor` shows `move alpha alpha -> vendor/alpha` first; `--into-workspace NAME` moves them into another registered workspace | [move repos](USAGE.md#move-repos) |
| 3.2 | How do I move a repo from one workspace to another? | from inside the destination folder: `cd ~/code/vendor && code-sync move alpha .` prints `[alpha] belongs to workspace [lab]; moving it to workspace [vendor]`, the plan (`workspace: lab:alpha -> vendor:alpha`, `folder: /home/me/code/lab/alpha -> /home/me/code/vendor/alpha`) and asks `Change the workspace of [alpha] from [lab] to [vendor]? (Y/n)`; explicit: `code-sync move alpha --into-workspace vendor --into tools`; the source keeps the name on its `removed` list so `refresh` does not re-add it | [into another workspace](USAGE.md#3-into-another-workspace-explicit) |
| 3.3 | Can `move` go to another disk? | no; it is one `rename` call, so the target must be on the same filesystem; otherwise it errors and nothing changes; clone there instead (`code-sync remove alpha`, then `add` it in the other workspace) | [move repos](USAGE.md#move-repos) |
| 3.4 | How do I drop a repo but keep the clone? | `code-sync remove alpha` (`--dry` shows `remove alpha entry only`): the folder stays; `code-sync remove alpha --delete` also deletes the folder, only when it is clean and not ahead, else `skip ... local changes` | [remove repos](USAGE.md#remove-repos) |
| 3.5 | How do I give a repo a short handle? | `code-sync set alpha --nickname "main app"` then `code-sync sync "main app"`; `code-sync set alpha --nickname ""` clears | [names and groups](USAGE.md#names-nicknames-groups-descriptions) |
| 3.6 | How do I rename a repo? | `code-sync rename old-tool alt-tool` (= `code-sync set old-tool --name alt-tool`); `refresh` matches by URL, so the new name survives; the old name still resolves through the path | [names and groups](USAGE.md#names-nicknames-groups-descriptions) |
| 3.7 | How do I rename a workspace? | `code-sync workspace rename lab research` prints `workspace lab -> research`; `research.toml`, its history and log are renamed, the registry and the default follow, `-w research` works at once | [names and groups](USAGE.md#names-nicknames-groups-descriptions) |

## 4. Options and scripting

| # | Question | Answer | More |
|---|---|---|---|
| 4.1 | Can I script it? | `--json` before any command: `code-sync --json status \| jq -r '.data[] \| select(.state == "ahead") \| .name'`; one document with a fixed envelope (`code-sync` {version, built, commit, schema}, `command`, `options`, `workspace`, `started`, `elapsed_ms`) and the command's `data`; errors come in the same shape with `error` set and a non-zero exit | [scripting](USAGE.md#scripting) |
| 4.2 | How do I sort or narrow the list? | `code-sync list --order synced --desc` (newest sync first; columns: group name nickname state synced path url file), `code-sync list --full` adds the description; `code-sync list craft` keeps rows whose name, nickname, group or path contains `craft` | [daily](USAGE.md#daily) |
| 4.3 | How do I see every repo across the workspaces? | `code-sync -l --all` (one table, workspace first, numbered across); `code-sync -l --all lab` keeps rows whose workspace (name or id) or repo contains the word; `code-sync -w` lists the workspaces themselves with ids | [daily](USAGE.md#daily) |
| 4.4 | Which workspace does a command use, and how do I pick another? | the one whose folder you are in: `cd ~/code/lab && code-sync -l` lists `lab` (a local `code-sync.toml` found by walking up first, else the registered root around you, deepest first); outside every root the default (`*` in `code-sync -w`); pick another with `code-sync -w vendor -l`, `-w v1 -l` (id) or `-c ~/x/code-sync.toml -l` | [commands](../README.md#commands) |
| 4.5 | How do I see the git commands it runs? | `code-sync -V sync alpha` echoes every git command with its folder, ready to paste: `+ git -C /home/me/code/lab/alpha fetch --prune`; `-VV` adds the outcome under each (`= ok`, `= exit 128: fatal: ...`); `code-sync -Q sync` prints errors only | [commands](../README.md#commands) |
| 4.6 | Is there a short form of the commands? | `-i` init, `-a` add, `-m` move, `-s` sync, `-p` push, `-l` list, `-S` status, `-r` refresh, `-H` history, `-u` update, `-f` faq, `-C` completions (`-C bash`); bare `-w` is `workspace`, with `-l` list, `-d` / `-a` default (activate), `-r` rename: `code-sync -w -a s1` | [commands](../README.md#commands) |

## 5. Housekeeping

| # | Question | Answer | More |
|---|---|---|---|
| 5.1 | Completions do not show up. | `code-sync -C bash` (capital C) prints a script; `-c bash` is the config flag and says so; `code-sync update` writes the scripts for `code-sync` and `csync`: bash `~/.local/share/bash-completion/completions/code-sync`, zsh `~/.zfunc/_code-sync` (needs `fpath=(~/.zfunc $fpath)` before `compinit` in `~/.zshrc`), fish `~/.config/fish/completions/code-sync.fish`; open a new shell; another shell by hand: `code-sync completions bash\|zsh\|fish > FILE`; a bash alias needs `complete -F _code__sync gss` | [after an install](USAGE.md#after-an-install-or-upgrade) |
| 5.2 | I upgraded; what now? | `code-sync update`: prints `settings: up to date` (or `upgraded`), `workspace .../lab.toml: ok` per file, `completions: ...` per shell script; `just install` runs it after `cargo install` | [after an install](USAGE.md#after-an-install-or-upgrade) |
| 5.3 | Which workspace is the default, and how do I switch? | `code-sync -w` marks the default `*` and the current one `>`; `code-sync -w -a vendor` (= `workspace activate vendor`, `switch`, `default vendor`, `-w -d vendor`; the id `v1` works too) sets it; `code-sync workspace default --clear` unsets; the default only matters outside every registered folder; ids never shift when a workspace goes, `code-sync -w -n` (`workspace renumber`) closes the gaps | [commands](../README.md#commands) |
| 5.4 | Where are the sync runs and the event log kept? | `<workspace>.history.json` (last 50 runs) and `<workspace>.log` (every change) next to the workspace file, e.g. `~/.config/code-sync/workspaces/lab.log`; local file: `code-sync.history.json` / `code-sync.log` in the folder, add both to `.gitignore`; `code-sync log --set logs/lab.log` moves the log, `code-sync -c` shows both paths | [configuration](../README.md#configuration) |
| 5.5 | Which version is this? | `code-sync -v` (`--version`) prints `code-sync 1.0.0 (built 2026-10-19, commit 8f270a3)`; the same line heads every command on a terminal (not when piped, `--json` or `-Q`); `code-sync --json config \| jq '.["code-sync"]'` gives version, build date, commit and schema (the same block heads every `--json` document) | [commands](../README.md#commands) |
