# list available recipes
default:
    @just --list

# debug build for this machine -> target/debug/{code-sync,csync}; extra flags go to cargo
build *args:
    cargo build {{args}}

# lint, then optimised build for this machine -> target/release/{code-sync,csync}
release *args:
    just lint
    just build --release {{args}}

# format the code
fmt:
    cargo fmt

# format check + clippy, warnings are errors
lint:
    cargo fmt --check
    cargo clippy --all-targets -- -D warnings

# integration tests: config, git (temp bare repo), github (fixtures), sync, tui reducer; no network
# (CODE_SYNC_OFFLINE keeps sync / add / refresh / the popup from asking GitHub)
test:
    CODE_SYNC_OFFLINE=1 cargo test

# everything CI runs
check: lint test

# completion scripts checked in real bash, zsh and fish (Docker): builds docker/completions/Dockerfile and runs its cases
test-completions:
    docker build -f docker/completions/Dockerfile -t code-sync-completions .
    docker run --rm code-sync-completions

# Recordings for the documentation (Docker + VHS; docker/demo/). The image builds the binaries and a
# made-up world (three workspaces, thirteen repos, no network: the container runs with --network none);
# the scenes under docker/demo/scenes/ are what is typed. docs/FEATURES.md names every picture.
demo_film := "start status sync dashboard dashboard-sync push"

# the feature pictures docs/assets/features/*.png and the film docs/assets/demo.gif, from the same scenes (about 8 minutes, plus the Rust build the first time)
demo: features
    docker run --rm --network none --hostname demo-box -v "$PWD/docs/assets:/out" code-sync-demo film {{demo_film}}

# only the pictures; `just features sync dashboard` retakes those scenes (about 25 s each)
features *scenes:
    docker build -f docker/demo/Dockerfile -t code-sync-demo --build-arg CODE_SYNC_GIT_HASH=$(git rev-parse --short HEAD) .
    docker run --rm --network none --hostname demo-box -v "$PWD/docs/assets:/out" code-sync-demo stills {{scenes}}

# print the dashboard, settings and detail popups as text (no terminal needed)
snapshot:
    cargo test --test render_snapshot -- --nocapture

# run the tool from source: just run status
run *args:
    cargo run -q -- {{args}}

# install code-sync and csync into ~/.cargo/bin (deps pinned to Cargo.lock), then `code-sync update`:
# settings/workspace files to the current schema, completions for $SHELL; extra flags go to cargo
install *args:
    cargo install --path . --force --locked {{args}} && code-sync update

# Static x86_64 builds: one file that runs on any x86_64 Linux, no glibc
# version to match. Needs the musl target once:
#   rustup target add x86_64-unknown-linux-musl
static_target := "x86_64-unknown-linux-musl"

# static x86_64 debug build -> target/x86_64-unknown-linux-musl/debug/code-sync; extra flags go to cargo
build-static *args:
    cargo build --target {{static_target}} {{args}}

# lint, then static x86_64 release build, the files the install script and tarballs ship
release-static *args:
    just lint
    just build-static --release {{args}}
    @echo "-> target/{{static_target}}/release/{code-sync,csync}"

# aarch64 builds via `cross` (Docker/Podman container with the aarch64 toolchain).
# Needs `cargo install cross` and Docker running; the first run pulls the image. Also static musl.
aarch64_target := "aarch64-unknown-linux-musl"

# aarch64 debug build -> target/aarch64-unknown-linux-musl/debug/code-sync (not runnable here); extra flags go to cross
build-aarch64 *args:
    cross build --target {{aarch64_target}} {{args}}

# lint, then aarch64 release build for the release tarball (not runnable here; see test-aarch64)
release-aarch64 *args:
    just lint
    just build-aarch64 --release {{args}}
    @echo "-> target/{{aarch64_target}}/release/{code-sync,csync}"

# the test suite on aarch64, under QEMU
test-aarch64:
    cross test --target {{aarch64_target}}

# end-to-end against a throwaway bare remote and an isolated HOME: init, add, sync, dirty sync, status, history
smoke:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build -q
    bin="$PWD/target/debug/code-sync"
    tmp="$(mktemp -d)"
    trap 'rm -rf "$tmp"' EXIT
    export HOME="$tmp/home" XDG_CONFIG_HOME="$tmp/home/.config"
    export GIT_AUTHOR_NAME=smoke GIT_AUTHOR_EMAIL=smoke@localhost GIT_COMMITTER_NAME=smoke GIT_COMMITTER_EMAIL=smoke@localhost
    cd "$tmp"
    git init -q --bare -b main remote.git
    git clone -q remote.git upstream 2>/dev/null
    (cd upstream && git checkout -q -b main && echo one > a.txt && git add . && git commit -qm one && git push -q -u origin main)
    mkdir ws && git clone -q remote.git ws/clone 2>/dev/null
    "$bin" init --root ws
    "$bin" --dry add ws/clone | grep -q '^add '
    "$bin" add ws/clone --yes </dev/null
    (cd upstream && echo two > b.txt && git add . && git commit -qm two && git push -q)
    "$bin" sync
    echo dirty > ws/clone/a.txt
    "$bin" sync </dev/null
    grep -q 'on_dirty = "fetch"' home/.config/code-sync/workspaces/ws.toml
    "$bin" --dry sync --fetch-only && "$bin" status && "$bin" history && "$bin" workspace list
    (cd ws/clone && git commit -qam local)
    "$bin" --dry push | grep -q '^push '
    "$bin" push --yes | grep -q 'pushed 1 commits'
    echo "smoke ok"
