# FAQ

**GitHub says 64 repos, `add` recorded 50. Where are the rest?**
Forks and archived repos are skipped by default. `add <owner>
--include-forks --include-archived` lists them; they land in
`<owner>/forks/` and `<owner>/archived/` (`{kind}` in `structure`).

**Where is my config?**
`~/.config/code-sync/settings.toml` (global) and
`~/.config/code-sync/workspaces/<folder>.toml` (one per workspace, the repo
list and sync state). `init --local` keeps `code-sync.toml` in the folder
instead. `code-sync workspace list` shows every registered file.

**Is there a repo limit?**
No. Listings are paged (100 per request, every page followed). The `50` in
the files is the history cap: `<workspace>.history.json` keeps the last 50
runs.

**Will `sync` ever overwrite my changes?**
No. Clean repos are fast-forwarded; dirty repos are handled per `on_dirty`
(`fetch` default: fetch only; `stash`: stash, pull, pop; `skip`). Nothing
resets, cleans, force-pulls or force-pushes. Diverged branches are reported,
not resolved.

**I removed repos, will `refresh` add them back?**
No. Every removed name is kept in the group's `removed` list and skipped
by listings. `refresh --removed` offers them again in the picker; the ones
you do not pick stay removed. `remove --forks` / `--archived` also switch
the group's `include_forks` / `include_archived` off.

**How do I move repos to another folder?**
`code-sync move NAMES... --into DIR` (keeps folder names) or `move NAME
--to PATH` (exact). Add `--into-workspace NAME` to move them into another
registered workspace. Paths climbing out of the workspace folder are caught
with a question. Scenarios with output: `docs/USAGE.md`.

**Can `move` go to another disk?**
No. It is one `rename` call, so the target must be on the same filesystem;
otherwise it errors and nothing changes. Clone there instead.

**`sync -n` stopped working.**
`-n` / `--dry-run` were replaced by one global `--dry` before the command:
`code-sync --dry sync`, `--dry push`, `--dry remove`, `--dry move`, `--dry
add`, `--dry refresh`.

**Can I script it?**
`--json` before any command prints one document with a fixed envelope
(tool version, command, options, workspace, timing) and the command's
`data`; errors come in the same shape with `error` set. See README
"Global flags" and `docs/USAGE.md` "Scripting".

**What does `add --mine` need?**
A token: `$GITHUB_TOKEN`, then `$GH_TOKEN`, then `gh auth token`. Public
owners work without one (60 requests/hour).

**Two folders with the same name?**
The second `init` becomes `<name>-2.toml`; `init --name other` picks a
name. `-w NAME` matches the file stem (or the folder name for a local
file).

**Completions do not show up.**
Run `code-sync update` (also run by `just install`); it writes scripts for
both `code-sync` and `csync` into the shell's user directory. zsh needs
`fpath=(~/.zfunc $fpath)` before `compinit` in `~/.zshrc`. Then open a new
shell. Another shell: `code-sync completions bash|zsh|fish > <file>`.

**Which command touches a remote?**
Only `push` (plain `git push`, no force, no tags). Everything else reads
(`fetch`, `clone`, `pull --ff-only`, GitHub listings).

**JSON instead of TOML?**
`init --format json`, or `defaults.format = "json"` in the global file. The
extension decides; a file is written back in the format it was read from.
