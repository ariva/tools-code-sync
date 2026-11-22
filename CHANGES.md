# CHANGES

## v1.1.0 — 2026-11-22

### Summary
Workspace tooling, repo and owner info with activity verdicts, bulk selection and a richer dashboard

### Breaking Changes
- Rework `init` and `add`: `init` writes the settings and a workspace for the current folder, repos come in with `add` (an owner URL, one repo, `--mine`, a clone or a folder of clones with `--depth`) (ec3a005)
- Replace the per-command `--dry-run` with one global `--dry` flag (271aa87)
- Rework short flags so `-c` is config, `-C` completions and `-j` sync concurrency (e8687c2)
- Change dashboard shortcuts for settings and columns to `o` and `C` (0354f54)
- Rework the state model: `needs-update` becomes `behind`, the working tree is a flag (`dirty`) next to the state, not a state; older files still load (d0eaf7a)

### New Features
- Add `add` command (a6b3046)
- Add `push` command for committed changes (4be01cd)
- Add shell completions for bash, zsh and fish (5e3df62)
- Clone archived repos and forks into `<owner>/archived/` and `<owner>/forks/` by default via the new `{kind}` structure placeholder (b6586cd)
- Add `remove` command that drops repos by name or `--forks` / `--archived` / `--gone`, deleting only clean clones with `--delete` (ffc4529)
- Add `move` command with `--into-workspace`; renames repo folders with `--into DIR` or `--to PATH` and updates workspace paths (ec34393)
- Make `--json` emit every command's output as one JSON envelope (8d9d5d0)
- Sort `list` output by name unless `--order file` (55fef58)
- Add `set` command and `workspace rename` (0b2b722)
- Sort dashboard rows like `list --order`, with a columns popup for the order and the visible columns (34f77d3)
- Add the dashboard edit popup with a one-line editor (826eb6a)
- Unify list / dashboard column order and cell rendering in one shared list; make path and url opt-in dashboard columns (826eb6a)
- Add `?` / `h` help popup listing every dashboard key (b9047e8)
- Add `faq` command (d12ec82)
- Extend workspace selection with ids, cwd lookup and a bare `-w` (8f270a3)
- Add `list --all [WORD...]` cross-workspace filtering (8f270a3)
- Give commands short flags and feed workspace names into bash / zsh / fish completion (8f270a3)
- Improve `move`: a bare last positional is the `--into` folder, cross-workspace sources are found, targets outside the root are matched against every registered workspace (ea067c0)
- Add `config` command showing where the settings and workspace files are (816ca62)
- Add the event log module and the `log` command (d0eaf7a)
- Show a version / build / commit header on every command a person reads (d0eaf7a)
- Add `status --full` and the `list` sync column (d0eaf7a)
- Make workspace ids stable by saving them in the settings, with a `workspace renumber` command to reassign them in registry order (0eea1ea)
- Extend completion scripts with repo names, short-flag dispatch and option pruning (6a2ae99)
- Add `rename OLD NEW` command (c0af360)
- Add submodule sync support: `git submodule update --init --recursive` after every clone and pull (20e1923)
- Add the `--no-submodules` repo setting when adding, to skip submodules on sync (a6ad3d6)
- Add `set --sync true|false`, so a repo left unchecked after `refresh` can be turned on later (5a69bc8)
- Add `info` command showing one repo in depth: entry, live git state, commits, branches, submodules, GitHub counts and an activity verdict with configurable thresholds (3447a76)
- Rework `info` output into seven numbered sections, the same numbers for every repo; the dashboard detail popup shows the same rows (755ccfe)
- Add `:` jump to a row number in the dashboard, page up / down and home / end in every list, a `no.` column and a `local commit` column (3cdf226)
- Add the verdict column to the dashboard (acef100)
- Add the verdict column to the `list` command (616b8d3)
- Add `set --forks` / `--archived` / `--gone` / `--owner URL`, the selectors `remove` has, so `set --forks --sync false` untracks every fork (ab18929)
- Make `remove` ask with a picker (every repo checked, `#no`, group, nickname, url per row) and a yes / no with the count (ab18929)
- Read GitHub metadata (fork, archived, default branch, last push) for single repos on `add` and `refresh`, and on every `sync` (ab18929)
- Add filter tabs and line scrolling to the dashboard sync progress popup, with `#no` per row (866fb50)
- Sync repos in `no.` order and list the progress popup rows by number (f0c5d30)
- Add `--state` and `--verdict` selectors to `set` and `remove` (bb2c2a0)
- Ask which workspace to use with a picker when run outside every workspace tree (990270d)
- Make a bare `-w` open a workspace picker that lands in that workspace's dashboard (35c871c)
- Make `info` accept an owner URL (account, listing counts, activity split, the group following it) and add an `I` owner popup to the dashboard (f3971a1)

### Fixes
- Auto-number clashing workspace names in `init`, keep the error only for an explicit `--name` (c06ec0a)
- Confirm push one repo at a time (70ac65d)
- Dedupe cross-workspace moves (d0eaf7a)
- Make sure the `refresh` picker cancelled with `esc` writes nothing, so new repos are offered again (5a69bc8)
- Make `refresh --removed` offer forks and archived repos again although the group's filter now excludes them (ab18929)
- Make `set` honour `--dry` (ab18929)
- Make `info <URL>` use the workspace that has the URL, else none (5fcf543)

### Other
- Add the FAQ row on `refresh` (30765dc)
- Pin the Rust toolchain to stable 1.100.0 (ef92f02)

## v1.0.0 — 2026-10-10

### Summary
First release: clone a GitHub owner's repositories and keep them up to date without touching local changes, with a terminal dashboard

### New Features
- Add `init <url>`: list a GitHub user or organisation (org first, then user) or record a single repository, write `code-sync.json`, offer to clone (1e1840d)
- Add `init --mine`: own repositories and organisations through a token, with a picker for organisations and repositories (1e1840d)
- Add `init --dir <folder> [--depth N]`: import existing clones as a `dir` group from origin, HEAD and dirtiness (1e1840d)
- Add `sync`: fast-forward clean clones, clone missing ones, fetch dirty ones; `--fetch-only`, `--pull`, `--dry-run`, `-c N`, `--all`, names or paths, `--refresh` (1e1840d)
- Ask once per dirty repository how to sync it (fetch only, stash/pull/pop, skip) and store the answer as `on_dirty`; never reset, clean or force-pull, report diverged branches (1e1840d)
- Add `status`: branch, ahead/behind, staged/unstaged/untracked, last sync time and commit; `--fetch`, `--uncommitted`, `--behind`, `--json` (1e1840d)
- Add `refresh`: re-list GitHub groups, offer new repositories in a picker (or enable with `-y`), mark vanished ones `gone`, mark `needs-update` on a newer `pushed_at` (1e1840d)
- Add the terminal dashboard (`code-sync`, `tui`, `select`): repo table with sync toggles, search, detail popup, dirty prompt, sync progress with filters and a changelog of new commits, history, workspaces, settings (1e1840d)
- Add workspaces: marker file found by walking up from the current directory, `-C FILE`, `-w PATH|NAME`, global registry with `workspace list | default` (1e1840d)
- Read and write configuration as JSON or TOML by file extension, in the same format it was read; global `settings.toml`, workspace `code-sync.json`; precedence flags, workspace, global, built-in (1e1840d)
- Add `history`: the last 50 sync runs (1e1840d)
- Read the token from `$GITHUB_TOKEN`, `$GH_TOKEN` or `gh auth token`, never store it; public owners work without one (1e1840d)
- Ship two binaries, `code-sync` and `csync` (1e1840d)

### Other
- Add integration tests against a temporary bare remote and API fixtures, and a headless render of every dashboard screen; no test touches the network (1e1840d)
- Add a `justfile` with `check`, `smoke`, `snapshot`, static musl and aarch64 recipes (1e1840d)
- Add README and `docs/ARCHITECTURE.md` (1e1840d)
- Create the Rust scaffold (fa1e52e, 1fa8ee6)
