// Serves a built page on this computer and hands the throwaway Atrium what is its own: the pair link and the WebSocket.
// It adds no right of its own: the browser pairs with the link's secret and the server checks its cookie, as always.
//
//   ATRIUM_PAIR='<the pair link>' node prototype/web/serve.ts [folder] [port]
import { once } from 'node:events';
import { readFile, stat } from 'node:fs/promises';
import http from 'node:http';
import net from 'node:net';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { promisify } from 'node:util';
import { brotliCompress, constants } from 'node:zlib';

const compress = promisify(brotliCompress);
const TYPES: Record<string, string> = {
  '.css': 'text/css', '.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.json': 'application/json', '.wasm': 'application/wasm',
  '.ttf': 'font/ttf', '.woff2': 'font/woff2', '.svg': 'image/svg+xml', '.png': 'image/png', '.webp': 'image/webp', '.webmanifest': 'application/manifest+json',
};
/** The port of the Atrium its owner works in: nothing is ever sent to it. */
const EVERYDAY_PORT = 4848;

/** The port and the path of a pair link to a throwaway server of this computer. */
export function upstreamOf(pair: string | undefined) {
  const found = /^http:\/\/(?:127\.0\.0\.1|localhost):(\d+)(\/pair\?secret=[!-~]+)$/.exec(pair?.trim() ?? '');
  if (!found) throw new Error('set ATRIUM_PAIR to the pair link of a throwaway Atrium of this computer (node prototype/gpui/bench/serve.ts prints one)');
  const port = Number(found[1]);
  if (port === EVERYDAY_PORT) throw new Error(`port ${EVERYDAY_PORT} is the everyday Atrium: only a test server is served`);
  return { port, path: found[2]! };
}

interface Options {
  folder: string;
  /** the port of the throwaway Atrium */
  upstream: number;
  /** 0: a free one */
  port: number;
}

/** The names the page may be asked under. Another one is a site that points its name at this computer. */
function own(server: http.Server, request: http.IncomingMessage) {
  const { port } = server.address() as net.AddressInfo;
  return [`127.0.0.1:${port}`, `localhost:${port}`].includes(request.headers.host ?? '');
}

/** The file of the folder a path names; null when it is not one of it. */
function inside(folder: string, target: string) {
  let decoded: string;
  try {
    decoded = decodeURIComponent(target.split('?')[0]!);
  } catch {
    return null;
  }
  const file = path.join(folder, decoded === '/' ? 'index.html' : decoded);
  return !decoded.includes('\0') && file.startsWith(folder + path.sep) ? file : null;
}

export function serve({ folder, upstream, port }: Options) {
  const root = path.resolve(folder);
  /** compressed once: a large page takes seconds */
  const compressed = new Map<string, Promise<Buffer>>();

  async function file(request: http.IncomingMessage, response: http.ServerResponse) {
    const name = inside(root, request.url ?? '/');
    const found = name ? await stat(name).catch(() => null) : null;
    if (!name || !found?.isFile()) {
      response.writeHead(404).end();
      return;
    }
    const headers: http.OutgoingHttpHeaders = { 'content-type': TYPES[path.extname(name)] ?? 'application/octet-stream', 'x-content-type-options': 'nosniff', 'cache-control': 'no-cache', vary: 'accept-encoding' };
    let body: Buffer = await readFile(name);
    if (/\bbr\b/.test(String(request.headers['accept-encoding'] ?? ''))) {
      const key = `${name} ${found.mtimeMs}`;
      const done = compressed.get(key) ?? compress(body, { params: { [constants.BROTLI_PARAM_QUALITY]: 9 } });
      compressed.set(key, done);
      body = await done;
      headers['content-encoding'] = 'br';
    }
    response.writeHead(200, { ...headers, 'content-length': body.length }).end(body);
  }

  /** The pair link, as the server answers it: it sets the cookie and sends to the page. */
  function pair(request: http.IncomingMessage, response: http.ServerResponse) {
    const asked = http.request({ host: '127.0.0.1', port: upstream, path: request.url, headers: { host: `127.0.0.1:${upstream}` } }, (answer) => {
      // not the headers about the server's own connection: this one is another
      const kept = ['content-type', 'location', 'set-cookie'].flatMap((name) => answer.headers[name] === undefined ? [] : [[name, answer.headers[name]]]);
      response.writeHead(answer.statusCode ?? 502, Object.fromEntries(kept) as http.OutgoingHttpHeaders);
      answer.pipe(response);
    });
    asked.on('error', () => response.writeHead(502).end('The Atrium server is not there.'));
    asked.end();
  }

  const server = http.createServer((request, response) => {
    if (!own(server, request) || request.method !== 'GET') {
      response.writeHead(403).end();
    } else if (request.url?.split('?')[0] === '/pair') {
      pair(request, response);
    } else {
      file(request, response).catch(() => response.writeHead(500).end());
    }
  });

  server.on('upgrade', (request, socket, head) => {
    socket.on('error', () => socket.destroy());
    // a browser says which page opens a WebSocket: only the one served here may
    if (!own(server, request) || request.url !== '/ws' || request.headers.origin !== `http://${request.headers.host}`) {
      socket.end('HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n');
      return;
    }
    const behind = net.connect(upstream, '127.0.0.1', () => {
      const lines = [`GET /ws HTTP/1.1`];
      for (let i = 0; i < request.rawHeaders.length; i += 2) {
        const name = request.rawHeaders[i]!;
        const mine = { host: `127.0.0.1:${upstream}`, origin: `http://127.0.0.1:${upstream}` }[name.toLowerCase()];
        lines.push(`${name}: ${mine ?? request.rawHeaders[i + 1]}`);
      }
      behind.write(`${lines.join('\r\n')}\r\n\r\n`);
      behind.write(head);
      socket.pipe(behind).pipe(socket);
    });
    behind.on('error', () => socket.destroy());
    behind.on('close', () => socket.destroy());
    socket.on('close', () => behind.destroy());
  });

  return server.listen(port, '127.0.0.1');
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const { port: upstream, path: pairPath } = upstreamOf(process.env.ATRIUM_PAIR);
  const [folder = path.join(import.meta.dirname, 'dist'), port = '0'] = process.argv.slice(2);
  await stat(path.join(folder, 'index.html')).catch(() => {
    throw new Error(`no page in ${folder}: prototype/web/build.sh makes it`);
  });
  const server = serve({ folder, upstream, port: Number(port) });
  await once(server, 'listening');
  console.log(`http://127.0.0.1:${(server.address() as net.AddressInfo).port}${pairPath}`);
}
