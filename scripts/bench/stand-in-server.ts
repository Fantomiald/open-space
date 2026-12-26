// For the tests of the bench: a checkout whose server only prints its link, pairs a client and says what a writing
// session says. It is started the way the server of an older base is, with Node on server/index.ts.
import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';

/** `fault` is told to the stand-in: 'silent' never ends one session's writing, 'dies' leaves in the middle of it. */
export function standIn(folder: string, fault?: 'silent' | 'dies') {
  mkdirSync(path.join(folder, 'server'), { recursive: true });
  writeFileSync(path.join(folder, 'package.json'), '{"type":"module"}');
  writeFileSync(path.join(folder, 'server', 'index.ts'), `
import http from 'node:http';
import { WebSocketServer } from ${JSON.stringify(import.meta.resolve('ws'))};

const server = http.createServer((_, res) => res.writeHead(302, { 'set-cookie': 'office=made-up', location: '/' }).end());
const sockets = new WebSocketServer({ server, path: '/ws' });
let writers = 0;
const say = (message) => { for (const socket of sockets.clients) socket.send(JSON.stringify(message)); };
sockets.on('connection', (socket) => socket.on('message', (data) => {
  const { sessionId, text } = JSON.parse(String(data));
  const writer = ++writers;
  // without a number of steps it writes until the server is stopped, as the speed test's writers do
  const calls = 3 * Number(/write (\\d+) steps/.exec(text)?.[1] ?? Infinity);
  const event = (ev) => say({ t: 'ev', sessionId, ev });
  let n = 0;
  event({ k: 'start' });
  const writing = setInterval(() => {
    if (n < calls) return event({ k: 'act', detail: 'npm test #at=' + Date.now() + ' ' + n++ });
    clearInterval(writing);
    if (${JSON.stringify(fault)} === 'dies') process.exit(1);
    if (${JSON.stringify(fault)} === 'silent' && writer === 1) return;
    event({ k: 'end' });
  }, 50);
}));
server.listen(Number(process.env.PORT), '127.0.0.1', () => console.log('http://127.0.0.1:' + process.env.PORT + '/pair?secret=made-up'));
`);
  return folder;
}
