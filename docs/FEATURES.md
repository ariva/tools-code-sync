# code-sync — features

What code-sync does, with a picture of the real screen for each feature. The pictures are recorded from the program (`just demo`) in a made-up world: three workspaces, thirteen repositories, no network. Each section ends with a link to the full description. The same scenes, played in one go: [the demo film](assets/demo.gif).

## Workspaces

### A workspace and its repositories in two commands

Command: `code-sync init`, `code-sync add <url|path>...`

`init` writes the global settings once and a workspace file for the folder you are in, and makes it the default. `add` records repositories in that file: a GitHub user or organisation, single repositories by URL, an existing clone or a folder of clones. It offers to clone what is missing, each repository into `owner/repo` under the workspace folder.

<p><img src="assets/features/init-add.png" alt="code-sync init, then add with six repository URLs: six repos recorded and cloned" width="860"></p>

### Several workspaces, each with a short id

Command: `code-sync workspace list`, `-w NAME|ID`

Every folder you run `init` in becomes a workspace of its own. `workspace list` shows them with their id (`p1`, `g1`, `l1`), folder, number of repos and last sync; `*` marks the default, `>` the one you are in. A command uses the workspace whose folder you are in, and `-w` picks another by name or id from anywhere.

<p><img src="assets/features/workspaces.png" alt="workspace list: planet-express (default, current), garage and lab with ids, folders and repo counts" width="860"></p>

→ [Quick start](../README.md#quick-start) · [Commands](../README.md#commands) · [Worked examples](USAGE.md)

## Sync

### Where every clone stands, without the network

Command: `code-sync status`

One row per repository, read from the clones: branch, state against its upstream, commits ahead and behind, and local changes as `+staged ~unstaged ?untracked`. Nothing is fetched unless you add `--fetch`; `--uncommitted` and `--behind` keep only those rows.

<p><img src="assets/features/status.png" alt="status: six repos, one dirty with ~1 ?1, one ahead by one commit" width="860"></p>

### The plan before anything runs

Command: `code-sync --dry sync`

`--dry` in front of a command prints what it would do and changes nothing: for `sync` one line per repository, `clone`, `pull`, `fetch`, `stash`, `ask` or `skip`, with the reason. It works for `push`, `add`, `move`, `remove` and `refresh` too.

<p><img src="assets/features/sync-dry.png" alt="--dry sync: pull for five clean repos, ask for the dirty one" width="860"></p>

### Local changes are never overwritten

Command: `code-sync sync`

The first time a sync meets a repository with local changes it asks what to do with it: fetch only (the default), stash, pull and pop, or skip. The answer is stored for that repository, so the question comes once.

<p><img src="assets/features/sync-dirty.png" alt="sync asks how to sync a repo with local changes: fetch only, stash pull pop, or skip" width="860"></p>

### One run brings everything up to date

Command: `code-sync sync`

Clean clones are fast-forwarded, missing ones cloned, dirty ones handled the way you chose. Every repository gets a line with its state, the new commit and what happened; a repository with commits of its own says how many are waiting to be pushed. The last line counts updated, cloned, skipped and failed.

<p><img src="assets/features/sync.png" alt="sync finished: three repos updated, one up to date, one with commits to push, the dirty one fetched only" width="860"></p>

→ [Commands](../README.md#commands) · [Dirty repos: on_dirty](../README.md#dirty-repos-on_dirty) · [Repo states](../README.md#repo-states)

## Push

### Committed work the other way

Command: `code-sync --dry push`, `code-sync push`

`push` is a plain push for every repository that is ahead of its upstream, listing the commits that go out. A repository that is also behind is skipped with "sync first"; nothing is forced. `--dry push` shows the plan.

<p><img src="assets/features/push.png" alt="--dry push lists one repo to push and five to skip; push -y pushes one commit" width="860"></p>

→ [Commands](../README.md#commands)

## Dashboard

### Every repository on one screen

Keys: `↑` `↓`, `space`, `a` / `n`, `q`

`code-sync` without a command opens the dashboard: one row per repository with its number, group, name, nickname, branch, ahead/behind, local changes, commit, state, activity verdict and the time of the last sync. `space` turns syncing of a repository off or on, saved at once; `a` and `n` do it for all visible rows.

<p><img src="assets/features/dashboard.png" alt="The dashboard: six repos in two groups with branch, changes, state, verdict and last synced" width="860"></p>

### Filter the list as you type

Keys: `/`, `enter`, `esc`

`/` filters by name, nickname, group, owner URL and description while you type. `enter` keeps the filter, `esc` clears it. `:` jumps to a row by its number instead.

<p><img src="assets/features/dashboard-filter.png" alt="Filter ship: only the two repos of the group ship are listed" width="860"></p>

### One repository in depth

Keys: `enter` / `i`; `d`, `u`, `m`, `o`, `e` inside

The detail popup has the same numbered sections as `code-sync info`: the entry, the activity verdict and its thresholds, state, local and remote commit, number of commits and authors, branches and submodules. From there `d` cycles what happens when the repository is dirty, `u` the auth, `m` submodules; `o` opens the folder.

<p><img src="assets/features/dashboard-detail.png" alt="Detail popup of smell-o-scope: repo, activity, state, commits and structure sections" width="860"></p>

### Sync from the dashboard and watch it

Keys: `s` / `S`, `f`, `p`

`s` syncs the selected repositories, `S` all of them, `f` only fetches. The progress popup gets a line per finished repository; its tabs keep all, updated, failed or skipped rows. `esc` hides it while the sync goes on, `p` brings it back.

<p><img src="assets/features/dashboard-progress.png" alt="Progress popup after a sync: six of six done, three updated" width="860"></p>

### What arrived, commit by commit

Keys: `c` in the progress popup

`c` adds the changelog: under every updated repository the commits the sync brought in, with hash and subject.

<p><img src="assets/features/dashboard-changelog.png" alt="Progress popup with the changelog: the new commits under each updated repo" width="860"></p>

### The history of runs

Keys: `H`

The last sync runs, newest first: when, how long, and how many repositories were updated, failed, skipped and cloned.

<p><img src="assets/features/dashboard-history.png" alt="History popup: two runs with their counters" width="860"></p>

### Edit a repository's entry in place

Keys: `e`

Group, name, nickname, branch, path, URL and description of the selected repository, with a one-line editor. Changing `path` renames the folder on disk, like `code-sync move`; an empty value clears group, nickname, branch or description.

<p><img src="assets/features/dashboard-edit.png" alt="Edit popup: group, name, nickname, branch, path, url, description" width="860"></p>

### Choose the columns and the sort order

Keys: `C`; `space`, `u` / `d`, `r` inside

The first row cycles the sort order; every other row is a column that `space` shows or hides and `u` / `d` move. `path`, `url` and `description` are off until you turn them on. The choice is saved per workspace.

<p><img src="assets/features/dashboard-columns.png" alt="Columns popup: sort order and the list of columns with their on and off marks" width="860"></p>

### Settings without opening a file

Keys: `o`

Sync mode, the default for dirty repositories, concurrency, auth, file format and dry run, each cycled with a key and saved.

<p><img src="assets/features/dashboard-settings.png" alt="Settings popup: sync_mode, on_dirty, concurrency, auth, format, dry_run" width="860"></p>

### Switch workspace

Keys: `w`; `enter`, `d` inside

All registered workspaces; `enter` switches the dashboard to one, `d` makes it the default.

<p><img src="assets/features/dashboard-workspaces.png" alt="Workspaces popup: planet-express, garage and lab" width="860"></p>

### Every key, one keypress away

Keys: `?` / `h`

The help popup lists the keys of the dashboard and of each popup.

<p><img src="assets/features/dashboard-help.png" alt="Help popup with the keys of the dashboard, detail, edit, columns and progress" width="860"></p>

→ [Dashboard](../README.md#dashboard)

## Looking things up

### One repository at the command line

Command: `code-sync info <REPO|NO|URL>`

The same sections as the dashboard's detail popup, for a repository named by name, nickname, number or URL. With a token or public access the last section adds GitHub's counts; `--local` leaves GitHub out.

<p><img src="assets/features/info.png" alt="info nose --local: the sections repo, activity, state, commits, structure, settings" width="860"></p>

### The last runs

Command: `code-sync history`

What the dashboard's `H` shows, at the command line; `-n N` limits the rows.

<p><img src="assets/features/history.png" alt="history: the last sync runs with duration and counters" width="860"></p>

### What changed in the workspace, and when

Command: `code-sync log`

The workspace's event log, kept next to the workspace file: what changed and when, from a new group or nickname to every sync run with its counters. `-n N` shows the last N entries, `--path` prints where the file is.

<p><img src="assets/features/log.png" alt="log -n 8: the last eight entries with their timestamps" width="860"></p>

### Common questions, answered by a command

Command: `code-sync faq [WORDS...]`

The questions of `docs/FAQ.md` with the command that answers each; words filter the list, a number picks one row.

<p><img src="assets/features/faq.png" alt="faq stash: the questions that mention stash, with their answers" width="860"></p>

→ [Commands](../README.md#commands) · [FAQ](FAQ.md)

## Scripting

### Every command as one JSON document

Command: `--json`

`--json` turns any command's output into one JSON document with the same envelope: version, command, options, workspace, timing and `data`. Nothing else is printed on stdout, so it pipes into `jq`.

<p><img src="assets/features/json.png" alt="status --json piped to jq: one line per repo with name, state, dirty and ahead" width="860"></p>

→ [Commands](../README.md#commands)
