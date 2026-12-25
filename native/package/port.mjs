// Gives the server the channel to its app that Electron's utility process gives it (server/app-port.ts), when the native
// app starts it with its own Node: `node --import port.mjs server/index.js` with OPEN_SPACE_APP=stdio. One JSON message
// a line: the server's on stdout, the app's on stdin. Everything else the server prints goes to stderr, which the app
// sends to server.log. A closed stdin means the app is gone or wants the server gone: it stops in order.
// What the server asks of the app about the iOS simulators (`simulatorHost`, server/app-port.ts) is answered here, with
// this Node: the process that shows them is server/simulator-host.js, beside the server.
import { fork } from 'node:child_process';
import path from 'node:path';
import { createInterface } from 'node:readline';

/** what the server's own shutdown has (10 s), and a little: after it, or if it was not listening yet, it goes anyway */
const LAST_MS = 12_000;
/** the cap of the light picture, in Mb/s: LIGHT_MBPS of server/app-port.ts */
const LIGHT_MBPS = '2';

/** what the process of the simulators gets of the environment: hostEnvironment of server/app-port.ts */
const hostEnvironment = (light) => ({
  ...Object.fromEntries(['PATH', 'HOME', 'USER', 'TMPDIR', 'LANG', 'DEVELOPER_DIR'].filter((name) => process.env[name] !== undefined).map((name) => [name, process.env[name]])),
  ...(light && { SERVE_SIM_MAX_BITRATE: LIGHT_MBPS }),
});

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
    postMessage: (message) => {
      if (message.t === 'simulatorHost') runHost(message);
      else send(`${JSON.stringify(message)}\n`);
    },
    on: (_event, listener) => {
      listeners.push(listener);
      if (gone) queueMicrotask(() => tell(listener, { t: 'shutdown' }));
    },
  };
  const hear = (data) => { for (const listener of listeners) tell(listener, data); };

  /** the processes that run, by `light`: one sharp and one light at most */
  const hosts = new Map();
  const stopHost = (light) => {
    const host = hosts.get(light);
    // out of the list first: the end of a process asked to stop is not told
    hosts.delete(light);
    host?.kill();
  };
  const stopHosts = () => { for (const light of [...hosts.keys()]) stopHost(light); };
  const runHost = ({ id, light, on }) => {
    stopHost(light);
    if (!on) return;
    const answer = (address) => hear({ t: 'simulatorHost', id, light, address });
    if (gone) {
      queueMicrotask(() => answer(null));
      return;
    }
    // what it prints goes where the server's goes: the log
    const host = fork(path.join(path.dirname(process.argv[1]), 'simulator-host.js'), [], { env: hostEnvironment(light), execArgv: ['--disable-sigusr1'], stdio: ['ignore', 2, 2, 'ipc'] });
    hosts.set(light, host);
    const ended = () => {
      if (hosts.get(light) !== host) return;
      stopHost(light);
      answer(null);
    };
    host.once('message', (message) => { if (hosts.get(light) === host) answer(message.address); });
    host.on('error', ended);
    host.once('exit', ended);
  };
  process.on('exit', stopHosts);
  createInterface({ input: process.stdin })
    .on('line', (line) => {
      let data;
      // a line cut by an app that died in the middle of it; never printed, it may hold a key
      try { data = JSON.parse(line); } catch { return; }
      hear(data);
    })
    .on('close', () => {
      gone = true;
      stopHosts();
      hear({ t: 'shutdown' });
      setTimeout(() => process.exit(0), LAST_MS).unref();
    });
}
