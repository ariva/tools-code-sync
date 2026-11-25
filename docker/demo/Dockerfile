# Recordings for the documentation: a rust stage builds the binaries, the
# VHS image (ttyd + ffmpeg + headless Chrome) plays the scenes: `record
# stills` writes the feature pictures, `record film` the demo GIF (`just
# demo`, `just features`). The scenes run in a world that `make-lab` builds
# inside the container, so nothing on screen comes from a real project.
FROM rust:1-slim-bookworm AS build
# .git is not in the build context; the recipes pass the hash for the version line
ARG CODE_SYNC_GIT_HASH=unknown
ENV CODE_SYNC_GIT_HASH=$CODE_SYNC_GIT_HASH
WORKDIR /src
COPY . .
RUN cargo build --release --locked

FROM ghcr.io/charmbracelet/vhs
# pngquant: stills as palette PNGs, a third of the size; jq: the --json scene
RUN apt-get update \
    && apt-get install -y --no-install-recommends git jq pngquant \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --shell /bin/bash dev
COPY --from=build /src/target/release/code-sync /src/target/release/csync /usr/local/bin/
COPY docker/demo /opt/demo/
WORKDIR /out
ENTRYPOINT ["/opt/demo/record"]
