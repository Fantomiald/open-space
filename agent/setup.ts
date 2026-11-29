// What the user pastes once in a terminal of a remote machine (hub side, not shipped): it checks Node, writes the
// agent's gate and installer under ~/.open-space-agent, lets Open Space's key in (that gate only, nothing forwarded),
// and prints the host key's fingerprint for the user to compare with the one Open Space shows.
import { MIN_AGENT_NODE_MAJOR } from '../shared/agent-protocol.ts';

const AUTHORIZED_KEY = /^ssh-ed25519 [A-Za-z0-9+/=]+( [\w@.-]+)?$/;

/**
 * Writes the files the hub sends (stdin: {"files": [{"path", "data" (base64)}]}) next to itself, each atomically, and
 * prints ok. Every name is checked before anything is written.
 */
const INSTALL_SCRIPT = `// Open Space agent installer: writes the files the hub sends, then prints ok.
import { mkdirSync, renameSync, writeFileSync } from 'node:fs';
import path from 'node:path';

const MAX_BYTES = 8 * 1024 * 1024;
const NAME = /^(agent|shared|server)\\/[a-z0-9-]+\\.ts$/;
const fail = (message) => { process.stderr.write('open-space-agent install: ' + message + '\\n'); process.exit(1); };

process.umask(0o077);
const chunks = [];
let size = 0;
for await (const chunk of process.stdin) {
  size += chunk.length;
  if (size > MAX_BYTES) fail('more than 8 MB');
  chunks.push(chunk);
}
let files;
try { files = JSON.parse(Buffer.concat(chunks).toString('utf8')).files; } catch { fail('not JSON'); }
if (!Array.isArray(files) || files.length === 0) fail('no files');
for (const file of files) {
  if (!file || typeof file.path !== 'string' || !NAME.test(file.path) || typeof file.data !== 'string') fail('bad file ' + JSON.stringify(file?.path));
}
for (const file of files) {
  const target = path.join(import.meta.dirname, file.path);
  mkdirSync(path.dirname(target), { recursive: true, mode: 0o700 });
  const temporary = target + '.' + process.pid + '.tmp';
  writeFileSync(temporary, Buffer.from(file.data, 'base64'), { mode: 0o600 });
  renameSync(temporary, target);
}
process.stdout.write('ok\\n');
`;

/** The forced command of Open Space's key, after the NODE= and DIR= lines setup writes: it picks, never runs what it is sent. */
const GATE_SCRIPT = `# Open Space agent gate: the only thing Open Space's key may run (authorized_keys command=).
export OPEN_SPACE_AGENT_DIR="$DIR"
case "$SSH_ORIGINAL_COMMAND" in
  install) exec "$NODE" --no-warnings "$DIR/install.mjs" ;;
  info)
    if [ -f "$DIR/agent/agent.ts" ]; then exec "$NODE" --no-warnings "$DIR/agent/agent.ts" info; fi
    printf '{"installed":false,"node":"%s"}\\n' "$("$NODE" --version)"
    ;;
  attach) exec "$NODE" --no-warnings "$DIR/agent/agent.ts" attach ;;
  *) echo "open-space-agent: this key only runs install, info or attach" >&2; exit 1 ;;
esac
`;

/** The snippet to paste on the machine, for Open Space's public key ("ssh-ed25519 AAAA… comment"). */
export function setupCommand(authorizedKey: string): string {
  if (!AUTHORIZED_KEY.test(authorizedKey)) throw new Error('not an ssh-ed25519 public key');
  const outdated = `Node.js $("$node" --version) is too old: Open Space needs ${MIN_AGENT_NODE_MAJOR} or later. Install the latest LTS (from NodeSource or with nvm), then paste this again.`;
  return `sh <<'OPEN_SPACE_SETUP'
set -e
fail() { printf 'Open Space: %s\\n' "$1" >&2; exit 1; }
node=$(command -v node || true)
[ -n "$node" ] || fail "Node.js is not installed. Install its latest LTS (from NodeSource or with nvm), then paste this again."
case "$node" in /*) ;; *) fail "node is not a program here: $node" ;; esac
major=$("$node" -p 'process.versions.node.split(".")[0]')
[ "$major" -ge ${MIN_AGENT_NODE_MAJOR} ] || fail "${outdated}"
dir="$HOME/.open-space-agent"
case "$node$dir" in *"'"*|*'"'*) fail "a quote in $node or $dir" ;; esac
umask 077
mkdir -p "$dir"
chmod 700 "$dir"
cat > "$dir/install.mjs" <<'OPEN_SPACE_INSTALL'
${INSTALL_SCRIPT}OPEN_SPACE_INSTALL
{
  printf "NODE='%s'\\nDIR='%s'\\n" "$node" "$dir"
  cat <<'OPEN_SPACE_GATE'
${GATE_SCRIPT}OPEN_SPACE_GATE
} > "$dir/gate"
chmod 600 "$dir/install.mjs" "$dir/gate"
[ -d "$HOME/.ssh" ] || mkdir -m 700 "$HOME/.ssh"
keys="$HOME/.ssh/authorized_keys"
[ -f "$keys" ] || { : > "$keys"; chmod 600 "$keys"; }
line="restrict,command=\\"sh $dir/gate\\" ${authorizedKey}"
if ! grep -qxF "$line" "$keys"; then
  if [ -s "$keys" ] && [ -n "$(tail -c 1 "$keys")" ]; then echo >> "$keys"; fi
  printf '%s\\n' "$line" >> "$keys"
fi
echo "Open Space: ready. Check that Open Space shows this fingerprint:"
for f in /etc/ssh/ssh_host_ed25519_key.pub; do if [ -f "$f" ]; then ssh-keygen -lf "$f"; fi; done
OPEN_SPACE_SETUP
`;
}
