# CHANGES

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
