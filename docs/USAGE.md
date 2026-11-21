# Usage scenarios

Worked examples, one per situation. Every command accepts `--dry` before
it (plan only, no questions), `-y` (no questions, defaults taken), and the
workspace selectors `-w NAME` / `-c FILE`. Layout used below:

```
~/code/lab/                            workspace "lab" (its root)
├─ alpha/  beta/  gamma/  delta/
└─ example-corp/delta-data/ ...
~/code/vendor/                         another folder; a workspace in some scenarios
```

## Set up and fill a workspace

```bash
cd ~/code/lab
code-sync init                                    # settings.toml once + workspaces/lab.toml, default
code-sync add https://github.com/example-corp             # lists the owner, asks, clones (plain repos only)
code-sync add https://github.com/example-corp --include-forks --include-archived
                                                  # forks -> example-corp/forks/, archived -> example-corp/archived/
code-sync add git@github.com:example-corp/tool.git     # one repo, ssh for that repo
code-sync add ../old-clone                        # an existing clone, kept where it is
code-sync add https://github.com/o/r --structure tools/r   # one repo, exact folder
code-sync add https://github.com/o/r --no-submodules       # submodules = false for the repos added now (clone skips them too)
```

`init` on a second folder named `lab` gets `lab-2.toml`;
`--name` picks a name. `init --local` keeps `code-sync.toml` in the folder.
Inside `~/code/lab` every command uses workspace `lab` without `-w`;
outside every registered root the default workspace is used.

## Daily

```bash
code-sync                       # dashboard: space toggles sync, s/S sync, P push, e edit, o settings, C columns, w workspaces, ? help
code-sync sync                  # clone missing, fast-forward clean, fetch dirty (per on_dirty); submodules updated after clone / pull
code-sync --dry sync            # the plan: clone / pull / fetch / stash / ask / skip + reason
code-sync sync alpha            # one repo, by name or path
code-sync list                  # table: no. sync group name nickname state tree last-synced last-commit path url, grouped first then by name (no git); alias ls
code-sync list to               # rows whose name, nickname, group or path contains the word (any of several words)
code-sync list --order synced --desc   # newest sync first (--asc is the default); columns: group name nickname state synced commit path url file
code-sync list --all            # every registered workspace in one table, workspace first (alias --all-workspaces); `-l --all`
code-sync -l --all story        # only rows whose workspace (name, id) or repo (name, nickname, group, path) contains the word; several words: any of them
code-sync info alpha            # one repo in depth: entry, verdict, live state, local and remote commit, commits / authors / age, branches, submodules, GitHub counts, active | quiet | stale; numbered sections (`4.2  remote commit`)
code-sync info 3 lab            # by number (row in `list`) or group; --local skips GitHub, --fetch runs git fetch first
code-sync info https://github.com/example-corp/alpha   # a URL outside the workspace: GitHub facts only
code-sync info https://github.com/example-corp         # an owner: account age, followers, repos / forks / archived, activity split, the group here
code-sync status                # per repo now: branch, state (up-to-date | ahead | behind | diverged), tree (clean | dirty), commits +/- (ahead/behind upstream), files (+staged ~unstaged ?untracked); --fetch first, --uncommitted, --behind, --full adds the description
code-sync push                  # repos ahead of upstream (state `ahead`), plain push; per repo: `push NAME +N`, its commits, `Push [NAME] (N commits)?` (-y: all)
code-sync refresh               # re-list owners: new repos go into a picker (name, kind fork | archived, last push, description; esc cancels, nothing written), gone ones get state gone
code-sync history               # last runs
code-sync faq                   # common questions and the command that answers each; `faq token` filters, `faq 2.3` picks one
code-sync -s; code-sync -l      # short forms: -I init -a add -m move -s sync -p push -l list -i info -S status -r refresh -H history -u update -f faq
code-sync -w                    # pick a workspace (current or default preselected), enter opens its dashboard; `--json -w` or a pipe lists instead
code-sync -w -l                 # the registered workspaces with their ids (r1, s1, s2: first letter + number); same as `workspace list`, `-w -l`
code-sync -w -a s1              # `workspace activate s1` (= `default`, `-w -d s1`): the one used outside their folders; `-w -r old new` renames
code-sync -w s1 -l              # with a name or id, -w selects: an id works wherever a name does
code-sync -c                    # where the files are: settings, workspaces dir, current workspace + history + log, default (= `config`)
code-sync log                   # the event log (what changed, when): last 20 lines; -n 0 all, --path, --set PATH (= `--log`)
```

A dirty repo met for the first time asks: `f` fetch only (default), `s`
stash/pull/pop, `k` skip. The answer is stored per repo (`on_dirty`).

## Workspaces

Inside a workspace folder (any depth) every command uses that workspace.
Elsewhere `-w` picks one, before the command:

```
$ code-sync -w -l                       # every workspace: id, name, root, repos; * default, > current
*  l1   lab                  /home/me/work/lab            41 repos
 > v1   vendor               /home/me/work/vendor         12 repos
$ code-sync -w vendor sync              # by name (the file's stem, as -w -l shows it; quote a name with spaces)
$ code-sync -w v1 list                  # by id (first letter + number, stable)
$ code-sync -w ~/oss status             # by folder (holds a code-sync.toml)
$ code-sync -w vendor                   # name and no command: that workspace's dashboard
$ code-sync -w                          # no name, no command: picker (current or default preselected), enter opens the dashboard
$ code-sync -w -a vendor                # make vendor the default (= workspace activate / default / -w -d)
```

Outside every workspace folder without `-w`: a terminal shows the picker with
the default preselected; one registered workspace is used as is; `--json`,
`-Q` or a pipe take the default, so scripts never wait. `code-sync info <URL>`
with URLs only never asks: the registered workspace that has the URL is the
context, else none at all (`no workspace`, the settings' thresholds).

## Names, nicknames, groups, descriptions

```
$ code-sync set alpha --nickname "main app" --description "Customer-facing service"
#1  yes  -  alpha  main app  Customer-facing service
$ code-sync list --full
no.  sync group name   nickname  state        verdict tree  last synced          local commit     path   url                                    description
1    yes  -     alpha  main app  up-to-date   active  clean 2026-10-15T17:05:48Z 2026-10-15 17:05 alpha  https://github.com/example-corp/alpha  Customer-facing service
$ code-sync set alpha beta gamma --group adobe   # one label on several repos
$ code-sync list                            # grouped rows first, by group then name; ungrouped last
$ code-sync sync adobe                      # a group label selects every repo in it
$ code-sync sync "main app"                 # nickname works wherever a name does
$ code-sync move "main app" --into vendor
$ code-sync set alpha --nickname ""          # clear it
$ code-sync set alpha --submodules false     # no `git submodule update --init --recursive` after its clone / pull (default true)
$ code-sync set alpha --sync false           # leave it out of `sync` (the picker checkbox); --sync true puts it back
$ code-sync set --forks --archived --sync false   # every fork and archived repo stays listed, `sync` skips them (--owner URL narrows)
$ code-sync set --verdict stale --sync false      # nothing pushed for a year: keep listed, stop syncing (--verdict quiet, --state error, ... combinable)
$ code-sync set --state error --sync false        # repos whose last sync failed
$ code-sync set alpha --active-days 30 --quiet-days 180   # this repo's own thresholds for `info`'s active | quiet | stale (default: settings, 90 / 365)
$ code-sync rename old-tool "alt:tool"       # = set old-tool --name "alt:tool"; refresh still knows it (matched by URL)
$ code-sync workspace rename lab research    # workspace file, history and registry follow
```

A word on the command line is looked up as a name first, then a nickname,
then a path, then a group. Quote anything with spaces. `list --order nickname` sorts by
it; `--full` is the only place the description is shown in the table.

## Move repos

### 1. Group inside the same workspace

```
$ code-sync move alpha beta gamma delta delta-data vendor     # the last word is the folder; same as --into vendor
move   alpha                alpha -> vendor/alpha
move   beta                 beta -> vendor/beta
move   gamma                gamma -> vendor/gamma
move   delta                delta -> vendor/delta
move   delta-data           example-corp/delta-data -> vendor/delta-data
> Move [alpha] [beta] [gamma] [delta] [delta-data]? (Y/n) y
5 repos moved, 0 skipped
```

Folders now under `lab/vendor/`; `path` updated, everything else on
the entry (sync flag, `on_dirty`, hash) unchanged.

### 2. Exact path for one repo

```
$ code-sync move delta-data --to vendor/data
move   delta-data           example-corp/delta-data -> vendor/data
```

### 3. Into another workspace, explicit

Start in `~/code/lab` (workspace "lab", or pass `-w lab` from anywhere):
`alpha` and `beta` are its repos at `lab/alpha` and `lab/beta`. The
destination `~/code/vendor` is workspace "vendor"
(`code-sync init --root ../vendor`, once).

```
$ code-sync move alpha beta --into from-lab --into-workspace vendor
move   alpha
workspace: lab:alpha -> vendor:from-lab/alpha
folder:    /home/me/code/lab/alpha -> /home/me/code/vendor/from-lab/alpha
move   beta
workspace: lab:beta -> vendor:from-lab/beta
folder:    /home/me/code/lab/beta -> /home/me/code/vendor/from-lab/beta
> Move [alpha] [beta] into workspace [vendor]? (Y/n) y
2 repos moved, 0 skipped
```

Folders at `~/code/vendor/from-lab/alpha` and `.../beta`. The entries
leave `lab.toml` (the group gets `removed = ["alpha", "beta"]`, so
`refresh` keeps them out) and appear in `vendor.toml`; `code-sync -w
vendor status` lists them. `--into .` puts them straight under the vendor
root.

The other way round works without naming workspaces: inside `~/code/vendor`
the current workspace is `vendor`, and a repo that is not there but in one
other registered workspace is moved from it.

```
$ cd ~/code/vendor
$ code-sync move alpha --into .
[alpha] belongs to workspace [lab]; moving it to workspace [vendor]
move   alpha
workspace: lab:alpha -> vendor:alpha
folder:    /home/me/code/lab/alpha -> /home/me/code/vendor/alpha
> Change the workspace of [alpha] from [lab] to [vendor]? (Y/n) y
1 repos moved, 0 skipped
```

`-y` answers the question; `--dry` stops after the plan. Across workspaces
each repo gets three lines: `move NAME`, `workspace: SRC:OLD -> DST:NEW`
(paths relative to each workspace root) and `folder: OLD -> NEW` with what
happens on disk in absolute paths, or `folder: stays, entry moves` for a
clone that already sits in the destination folder (recorded in `lab` by its
absolute path), or `folder: not cloned, entry only`.

### 4. Relative path climbs out, a workspace owns that folder

```
$ code-sync move alpha --into ../vendor
/home/me/code/vendor is inside workspace [vendor] (/home/me/code/vendor)
> Move the repos into workspace [vendor]? (Y/n) y
move   alpha
workspace: lab:alpha -> vendor:alpha
folder:    /home/me/code/lab/alpha -> /home/me/code/vendor/alpha
> Move [alpha] into workspace [vendor]? (Y/n) y
1 repos moved, 0 skipped
```

Answer `n` to the first question and you get
`Keep them in this workspace, outside its folder? [y/N]`: `n` does
nothing, `y` moves the folder and stores an absolute `path` in lab.

### 5. Relative path climbs out, nobody owns that folder

```
$ code-sync move alpha --into ../scratch
warning: /home/me/code/scratch is outside this workspace's folder (/home/me/code/lab); the code will no longer live under it
Proceed anyway? [y/N] n
```

`-y` proceeds; `path = "/home/me/code/scratch/alpha"`. To adopt it
later: `code-sync init --root ../scratch`, then
`code-sync move alpha --into . --into-workspace scratch`.

### 6. Dry run, any form

```
$ code-sync --dry move alpha beta --into ../vendor
/home/me/code/vendor is inside workspace [vendor] (...)
move   alpha
workspace: lab:alpha -> vendor:alpha
folder:    /home/me/code/lab/alpha -> /home/me/code/vendor/alpha
move   beta
workspace: lab:beta -> vendor:beta
folder:    /home/me/code/lab/beta -> /home/me/code/vendor/beta
```

No questions, nothing touched.

### 7. Skips, nothing forced

```
$ code-sync move alpha omega --into vendor
skip   alpha                already at vendor/alpha
skip   omega                target exists: vendor/omega
```

Exit code 1, nothing moved.

### 8. Errors, before anything moves

```
$ code-sync move nope --into vendor
error: unknown repo "nope"
$ code-sync move a b --to x
error: --to takes exactly one repo; use --into DIR for several
$ code-sync move a --into x --into-workspace lab
error: "lab" is the current workspace
$ code-sync move a --into x --into-workspace nope
error: workspace "nope" not registered; see `code-sync workspace list`
```

Always: one `rename` call per folder (uncommitted changes travel, same
filesystem only), repos not cloned yet change entry only, non-interactive
runs take the default shown in brackets.

## Remove repos

```
$ code-sync --dry remove --forks --owner https://github.com/example-corp --delete
delete #12   fork-one       forks  -  https://github.com/example-corp/fork-one  example-corp/forks/fork-one
delete #13   fork-two       forks  -  https://github.com/example-corp/fork-two  example-corp/forks/fork-two
skip   #14   fork-three     forks  -  https://github.com/example-corp/fork-three  local changes ~2
...
$ code-sync remove --forks --owner https://github.com/example-corp --delete
? 9 repos to remove (8 folders deleted). [x] = remove; space unchecks a repo to keep it; enter shows the yes/no; esc cancels
> [x] #12   fork-one       forks  -  https://github.com/example-corp/fork-one  delete folder
  [ ] #13   fork-two       forks  -  https://github.com/example-corp/fork-two  delete folder
  ...
? Remove 8 repos from the workspace and delete 7 clone folders? [y/N] y
8 repos removed, 7 folders deleted, 1 skipped
```

Every row starts checked; `space` unchecks a repo you want to keep, `enter`
takes the selection to a yes/no with the count (default yes without
`--delete`, no with it), `esc` cancels. `-y` skips both questions.

Without `--delete` only the entries go. Dirty or ahead folders are skipped
whole. `--forks` / `--archived` also turn the group's `include_*` off, and
every removed name is remembered, so `refresh` does not bring them back.

```
$ code-sync remove old-tool                     # one repo by name, folder stays
$ code-sync refresh --removed                    # offer remembered repos again in the picker
```

## Scripting

```bash
code-sync --json list | jq '.data.repos[] | select(.state != "up-to-date") | .name'
code-sync --json --dry sync | jq '.data.plan[] | select(.action == "clone") | .path'
code-sync --json sync | jq '.data.summary'
```

Every command gives the same envelope (`code-sync`, `command`, `options`,
`workspace`, `started`, `elapsed_ms`, `data`); README lists `data` per
command. A failure keeps the envelope and adds `error`.

## After an install or upgrade

```bash
just install            # cargo install + code-sync update
code-sync update        # files to the current schema, completions for $SHELL (both binaries)
```
