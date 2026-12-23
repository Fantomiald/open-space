# The machine of the lab (box.ts): this checkout's Atrium on Linux, with a made up repository to work in.
FROM node:24-bookworm
RUN apt-get update && apt-get install -y --no-install-recommends iptables && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY package.json package-lock.json ./
RUN ELECTRON_SKIP_BINARY_DOWNLOAD=1 npm ci --no-audit --no-fund
COPY . .
COPY scripts/machines-lab/tailscale /usr/bin/tailscale
RUN chmod +x /usr/bin/tailscale scripts/bench/fake-claude.ts \
  && git init -q -b main /work/repo && echo '# A made up project' > /work/repo/README.md \
  && git -C /work/repo add -A && git -C /work/repo -c user.name=Lab -c user.email=lab@example.com commit -qm 'Start'
ENV LAB_NAME=box.example.ts.net PORT=4848 OFFICE_DIR=/data OFFICE_ROOTS=/work CLAUDE_BIN=/app/scripts/bench/fake-claude.ts
CMD ["node", "scripts/machines-lab/box.ts"]
