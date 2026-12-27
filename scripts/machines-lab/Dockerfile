# Both computers of the lab, on Linux: this checkout's server, built here, a made up repository to work in, and the
# stand-ins. The machine runs box.ts, the laptop laptop.ts.
FROM rust:1.100.1-bookworm AS server
WORKDIR /src
# the version it says is the one of package.json
COPY package.json ./
COPY server server
COPY shared shared
COPY scripts/open-in-arc.applescript scripts/
RUN cargo build --locked --manifest-path server/Cargo.toml

# Node only runs the stand-ins and the two doors
FROM node:24-bookworm
RUN apt-get update && apt-get install -y --no-install-recommends iptables && rm -rf /var/lib/apt/lists/*
COPY --from=server /src/server/target/debug/snowkite-server /usr/local/bin/snowkite-server
WORKDIR /app
COPY package.json ./
COPY shared shared
COPY scripts scripts
COPY scripts/machines-lab/tailscale /usr/bin/tailscale
RUN chmod +x /usr/bin/tailscale scripts/bench/fake-claude.ts && mkdir -p -m 700 /lab /data \
  && git init -q -b main /work/repo && echo '# A made up project' > /work/repo/README.md \
  && git -C /work/repo add -A && git -C /work/repo -c user.name=Lab -c user.email=lab@example.com commit -qm 'Start'
ENV PORT=4848 OFFICE_DIR=/data OFFICE_ROOTS=/work CLAUDE_BIN=/app/scripts/bench/fake-claude.ts
CMD ["node", "scripts/machines-lab/box.ts"]
