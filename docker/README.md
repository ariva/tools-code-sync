# Docker images for code-sync

Images that check code-sync in environments the host does not have. Each
subfolder is one image with its own Dockerfile and a `just` recipe that
builds and runs it; none is needed to build or install code-sync.

| Folder | What it checks | Recipe |
|---|---|---|
| `completions/` | the bash, zsh and fish completion scripts of `code-sync` and `csync` in the real shells, one shared case list | `just test-completions` |

The build context is the repository root (`docker build -f
docker/<image>/Dockerfile .`), so an image can compile code-sync from
source in a `rust` stage; `.dockerignore` at the root keeps `target`,
`.git` and `.private` out of it.

## completions/

| File | Role |
|---|---|
| `Dockerfile` | `rust:1-slim-bookworm` builds `--release`; `debian:bookworm-slim` with bash, zsh and fish gets both binaries and, for each, the three scripts installed as README.md says (`/etc/bash_completion.d/<bin>`, `~/.zfunc/_<bin>`, `~/.config/fish/completions/<bin>.fish`) |
| `run.sh` | the entrypoint: reads `cases.txt`, asks each shell what it would offer, checks the expectations, exits 1 on the first miss with what was offered; the last line says how many cases passed and how long they took per shell (zsh dominates: a fresh interactive zsh with `compinit` per case) |
| `cases.txt` | one case per line: `shells \| command line \| +must -mustnot`; a space before the bar means "complete the next word", none means the last word is being typed; `all` or a comma list of `bash,zsh,fish`; the first word of the line is the binary |
| `zsh-complete.zsh` | zsh completion only runs inside the line editor, so an interactive zsh is driven through a pseudo-terminal (`zpty`): type the line, press Tab, read the screen until the prompt comes back or the output goes quiet |

How each shell is asked: bash by calling the script's `_<bin>` function (`_code__sync`: clap doubles the dash)
with `COMP_WORDS`/`COMP_CWORD` set as readline would; fish with its
built-in `complete -C "<line>"`; zsh through the pty harness. zsh and
fish list options only once a `-` is typed, so option cases end the
line with `--`.

Iterating on the cases without a rebuild (the image already has the binaries):

```bash
docker run --rm -v "$PWD/docker/completions:/opt/completions:ro" code-sync-completions
```

The scripts are plain `clap_complete` output, so a new command or flag
is picked up without code changes; add a case for it here. The textual
anchors in `tests/cli.rs` cover the scripts without Docker.
