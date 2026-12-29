// A process of its own for the pictures and the touches of the iOS simulators: serve-sim's native module runs here, so
// that a crash of it never takes the sessions down. Started by the server with the computer's own Node
// (server/drivers/src/simulators/host.rs).
//
// It listens on 127.0.0.1 behind an address nobody else knows, and serves only the picture, the size, the input and the
// elements of a device: none of serve-sim's page, shell or host actions.
import { randomBytes } from 'node:crypto';
import http from 'node:http';
import { simMiddleware } from 'serve-sim/middleware';

const base = `/${randomBytes(24).toString('hex')}`;
const SERVED = new RegExp(`^${base}/helper/[0-9A-F-]{36}/(?:stream\\.(?:mjpeg|avcc)|config|ws|ax|ax/snapshot|ax/settle)$`);
const ACT = new RegExp(`^${base}/helper/[0-9A-F-]{36}/ax/act$`);
const middleware = simMiddleware({ basePath: base, allowExec: false });
const isServed = (url, method = 'GET') => (method === 'POST' ? ACT : SERVED).test((url ?? '').split('?')[0]);

const server = http.createServer((req, res) => {
  if ((req.method !== 'GET' && req.method !== 'POST') || !isServed(req.url, req.method)) { res.writeHead(404).end(); return; }
  middleware(req, res).catch(() => {
    if (!res.headersSent) res.writeHead(500);
    res.end();
  });
});
server.on('upgrade', (req, socket, head) => {
  if (isServed(req.url)) middleware.handleUpgrade(req, socket, head);
  else socket.destroy();
});

server.listen(0, '127.0.0.1', () => {
  console.log(JSON.stringify({ address: `http://127.0.0.1:${server.address().port}${base}` }));
});
// the server holds stdin open for as long as it wants the pictures, and its end is the end of this one
const over = () => process.exit(0);
process.stdin.on('end', over).on('error', over).resume();
