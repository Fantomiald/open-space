// Gives the server the channel to its app that Electron's utility process gives it (server/app-port.ts), when the native
// app starts it with its own Node: `node --import port.mjs server/index.js` with OPEN_SPACE_APP=stdio. One JSON message
// a line: the server's on stdout, the app's on stdin. Everything else the server prints goes to stderr, which the app
// sends to server.log. A closed stdin means the app is gone or wants the server gone: it stops in order.
import { createInterface } from 'node:readline';

/** what the server's own shutdown has (10 s), and a little: after it, or if it was not listening yet, it goes anyway */
const LAST_MS = 12_000;

if (process.env.OPEN_SPACE_APP === 'stdio') {
  // not for what the server starts: a session's own Node must keep its stdout
  delete process.env.OPEN_SPACE_APP;
  const send = process.stdout.write.bind(process.stdout);
  const print = process.stderr.write.bind(process.stderr);
  // the start says the link that lets a browser in, which has no place in a log
  const printed = (chunk, ...rest) => print(typeof chunk === 'string' ? chunk.replace(/(\/pair\?secret=)[^\s"'&]+/g, '$1…') : chunk, ...rest);
  process.stdout.write = printed;
  process.stderr.write = printed;
  // once the app is gone there is nobody to tell, and the server still has to save and stop
  process.stdout.on('error', () => {});
  process.stderr.on('error', () => {});

  const listeners = [];
  let gone = false;
  const tell = (listener, data) => listener({ data });
  process.parentPort = {
    postMessage: (message) => { send(`${JSON.stringify(message)}\n`); },
    on: (_event, listener) => {
      listeners.push(listener);
      if (gone) queueMicrotask(() => tell(listener, { t: 'shutdown' }));
    },
  };
  const hear = (data) => { for (const listener of listeners) tell(listener, data); };
  createInterface({ input: process.stdin })
    .on('line', (line) => {
      let data;
      // a line cut by an app that died in the middle of it; never printed, it may hold a key
      try { data = JSON.parse(line); } catch { return; }
      hear(data);
    })
    .on('close', () => {
      gone = true;
      hear({ t: 'shutdown' });
      setTimeout(() => process.exit(0), LAST_MS).unref();
    });
}
