// What the server reaches beyond itself when its MCP tools are called, all made up and all seen from outside: a
// Telegram (a proxy named in the server's environment, so nothing leaves the computer), a gh and an OpenCode first on its
// PATH, with a pgrep and an open that keep it from starting the computer's Chrome. Nothing here knows how the server is written.
import { execFileSync } from 'node:child_process';
import { once } from 'node:events';
import { chmodSync, readFileSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import https from 'node:https';
import type { AddressInfo } from 'node:net';
import path from 'node:path';
import { throwaway } from '../../scripts/bench/throwaway.ts';

const folder = throwaway().root;

/** A program of this name, first on the server's PATH. */
function program(name: string, script: string) {
  const file = path.join(folder, name);
  writeFileSync(file, script);
  chmodSync(file, 0o755);
}

// a session on the user's Chrome opens it when pgrep finds none: here it is always found, and nothing is ever opened
for (const name of ['pgrep', 'open']) program(name, '#!/bin/sh\nexit 0\n');

program('opencode', `#!/bin/sh
[ "$1" = --version ] && { echo 1.19.6; exit 0; }
exec "${process.execPath}" "${path.join(import.meta.dirname, 'opencode.ts')}"
`);

export const PULL_REQUEST = 'https://github.com/acme/app/pull/7';
const VIEW = {
  number: 7, url: PULL_REQUEST, title: 'Add a button', state: 'OPEN', isDraft: false, reviewDecision: '', latestReviews: [],
  statusCheckRollup: [{ status: 'COMPLETED', conclusion: 'SUCCESS' }], baseRefName: 'main', headRefName: 'feat/button', headRefOid: 'a1b2c3d4',
};
const SIGNED_IN = { hosts: { 'github.com': [{ state: 'success', login: 'dev', host: 'github.com' }] } };

program('gh', `#!/bin/sh
case "$1 $2" in
  '--version ') echo 'gh version 2.80.0' ;;
  'auth status') echo '${JSON.stringify(SIGNED_IN)}' ;;
  'pr view') echo '${JSON.stringify(VIEW)}' ;;
  *) echo "gh: unknown command" >&2; exit 1 ;;
esac
`);

/** A certificate authority of this run, and api.telegram.org's certificate under it. */
function certificates() {
  const file = (name: string) => path.join(folder, name);
  const openssl = (...args: string[]) => execFileSync('/usr/bin/openssl', args, { stdio: 'pipe' });
  const request = ['req', '-newkey', 'rsa:2048', '-nodes'];
  openssl(...request, '-x509', '-days', '2', '-subj', '/CN=contract', '-keyout', file('ca.key'), '-out', file('ca.pem'));
  openssl(...request, '-subj', '/CN=api.telegram.org', '-keyout', file('telegram.key'), '-out', file('telegram.csr'));
  writeFileSync(file('san'), 'subjectAltName=DNS:api.telegram.org\n');
  openssl('x509', '-req', '-days', '2', '-in', file('telegram.csr'), '-CA', file('ca.pem'), '-CAkey', file('ca.key'), '-set_serial', '1', '-extfile', file('san'), '-out', file('telegram.pem'));
  return { ca: file('ca.pem'), key: readFileSync(file('telegram.key')), cert: readFileSync(file('telegram.pem')) };
}
const { ca, key, cert } = certificates();

export interface Sent { method: string; body: string }

/** Telegram as much as a linked bot needs, behind a proxy; `sent`: what the bot posted to its chat. */
export async function telegram(t: { after: (done: () => void) => void }) {
  const sent: Sent[] = [];
  let messages = 100;
  const api = https.createServer({ key, cert }, (request, response) => {
    const method = request.url!.split('/').at(-1)!;
    const chunks: Buffer[] = [];
    request.on('data', (chunk: Buffer) => chunks.push(chunk));
    request.on('end', () => {
      const answer = (result: unknown) => response.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify({ ok: true, result }));
      // no message ever comes: the poll stays open until the server leaves
      if (method === 'getUpdates') return;
      if (method === 'getMe') { answer({ username: 'relay_bot' }); return; }
      if (method.startsWith('send')) {
        sent.push({ method, body: Buffer.concat(chunks).toString('utf8') });
        answer({ message_id: ++messages, chat: { id: 4242 } });
        return;
      }
      answer(true);
    });
  });
  const proxy = http.createServer();
  proxy.on('connect', (request, socket) => {
    socket.on('error', () => socket.destroy());
    // api.telegram.org and nothing else
    if (request.url !== 'api.telegram.org:443') { socket.end('HTTP/1.1 403 Forbidden\r\n\r\n'); return; }
    socket.write('HTTP/1.1 200 Connection Established\r\n\r\n');
    api.emit('connection', socket);
  });
  proxy.listen(0, '127.0.0.1');
  await once(proxy, 'listening');
  t.after(() => {
    proxy.closeAllConnections();
    api.closeAllConnections();
    proxy.close();
  });
  const url = `http://127.0.0.1:${(proxy.address() as AddressInfo).port}`;
  return {
    sent,
    /** the server's environment: its programs, this proxy and the authority to trust, as Node and the usual libraries read them */
    env: {
      PATH: [folder, path.dirname(process.execPath), '/usr/bin', '/bin'].join(path.delimiter),
      HTTPS_PROXY: url, NO_PROXY: '127.0.0.1,localhost', NODE_USE_ENV_PROXY: '1', NODE_EXTRA_CA_CERTS: ca, SSL_CERT_FILE: ca,
    },
  };
}
