# Docker images for code-sync

Images that check or record code-sync in environments the host does not have. Each
subfolder is one image with its own Dockerfile and a `just` recipe that
builds and runs it; none is needed to build or install code-sync.

| Folder | What it checks | Recipe |
|---|---|---|
| `completions/` | the bash, zsh and fish completion scripts of `code-sync` and `csync` in the real shells, one shared case list | `just test-completions` |
| `demo/` | nothing: it records the feature pictures (`docs/assets/features/*.png`) and the demo film (`docs/assets/demo.gif`) with VHS, in a made-up world | `just demo`, `just features [scene...]` |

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

## demo/

| File | Role |
|---|---|
| `Dockerfile` | `rust:1-slim-bookworm` builds `--release` (the recipes pass the commit hash as `CODE_SYNC_GIT_HASH`, read by `build.rs`, since `.git` is not in the context); `ghcr.io/charmbracelet/vhs` (ttyd, ffmpeg, headless Chrome) gets both binaries, `git`, `jq`, `pngquant`, a user `dev` and this folder as `/opt/demo` |
| `record` | the entrypoint. `record stills [scene...]`: one tape per scene in a fresh world, its `Screenshot` lines become `/out/features/<name>.png`, palette-reduced. `record film scene...`: the named scenes in one world, without their `Screenshot` lines, as `/out/demo.gif` |
| `header.tape` | settings of every recording: size, font, theme |
| `scenes/<id>.tape` | the body of a VHS tape: what is typed, `Sleep`, `Screenshot name.png`. Starts and ends at the prompt in `~/planet-express` on a cleared screen. `# world: empty` starts it from the remotes only; `# setup: <command>` runs unseen before it |
| `make-lab` | builds the world in the `dev` home: thirteen bare repositories under `~/.remotes` and three workspaces, `planet-express` (six repos, the one the scenes work in), `garage` (four), `lab` (three); modes `local` and `upstream` add work to sync and push |
| `enter` | first, hidden command of a tape: empties the `dev` home, runs `make-lab` and the scene's setup lines, becomes a `dev` shell |
| `bashrc` | the prompt of that shell |

No network: `make-lab` sets `url.<~/.remotes/>.insteadOf https://github.com/`
in the `dev` user's git config, so the workspace files and the screen show
GitHub URLs while every clone, fetch and push reads a local bare repository;
`CODE_SYNC_OFFLINE` is set in the shell, and the recipes run the container
with `--network none`. Repositories are added by repository URL only: an owner
URL (`add https://github.com/<owner>`) lists through GitHub's API even under
`CODE_SYNC_OFFLINE`, and a clone added by path is recorded with the rewritten
local URL (`git remote get-url` applies `insteadOf`).

The film's scenes and their order are `demo_film` in the `justfile`. A new
picture: a `Screenshot` line in a scene and an `<img>` in `docs/FEATURES.md`;
`tests/features.rs` (part of `just check`) fails while the document, the
scenes and the files in `docs/assets/features/` name different pictures.

Iterating on scenes without a rebuild (the image already has the binaries):

```bash
docker run --rm --network none --hostname demo-box -v "$PWD/docker/demo:/opt/demo:ro" -v "$PWD/docs/assets:/out" code-sync-demo stills dashboard
```
