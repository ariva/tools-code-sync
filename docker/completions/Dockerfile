# Shell completion check for code-sync: one image with bash, zsh and fish,
# the generated scripts installed for both binaries the way README.md says,
# and run.sh driving each shell's completion through cases.txt.
# `just test-completions`.
FROM rust:1-slim-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends bash zsh fish git ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/code-sync /src/target/release/csync /usr/local/bin/
COPY docker/completions/run.sh docker/completions/zsh-complete.zsh docker/completions/cases.txt /opt/completions/
# one registered workspace, so the dynamic parts (names and ids after -w) have something to offer
RUN mkdir -p /tmp/lab && code-sync init --root /tmp/lab --name lab \
    && git init -q /tmp/lab/alpha && git -C /tmp/lab/alpha remote add origin https://example.invalid/lab/alpha.git \
    && cd /tmp/lab && code-sync add alpha -y && code-sync set alpha --nickname main --group tools
RUN mkdir -p /root/.zfunc /root/.config/fish/completions /etc/bash_completion.d \
    && for b in code-sync csync; do \
         $b completions bash > /etc/bash_completion.d/$b \
         && $b completions zsh > /root/.zfunc/_$b \
         && $b completions fish > /root/.config/fish/completions/$b.fish; \
       done
ENTRYPOINT ["/opt/completions/run.sh"]
