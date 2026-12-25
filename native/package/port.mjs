// Gives the server the channel to its app that Electron's utility process gives it (server/app-port.ts), when the native
// app starts it with its own Node: `node --import port.mjs server/index.js` with OPEN_SPACE_APP=stdio. One JSON message
// a line: the server's on stdout, the app's on stdin. Everything else the server prints goes to stderr, which the app
// sends to server.log. A closed stdin means the app is gone or wants the server gone: it stops in order.
// What the server asks of the app about the iOS simulators and the dictation (`simulatorHost` and `dictationHost`,
// server/app-port.ts) is answered here, with this Node: the processes are server/simulator-host.js and
// server/dictation-host.js, beside the server.
import { fork } from 'node:child_process';
import path from 'node:path';
import { createInterface } from 'node:readline';

/** what the server's own shutdown has (10 s), and a little: after it, or if it was not listening yet, it goes anyway */
const LAST_MS = 12_000;
/** the cap of the light picture, in Mb/s: LIGHT_MBPS of server/app-port.ts */
const LIGHT_MBPS = '2';

const only = (names) => Object.fromEntries(names.filter((name) => process.env[name] !== undefined).map((name) => [name, process.env[name]]));
/** what the process of the simulators gets of the environment: hostEnvironment of server/app-port.ts */
const hostEnvironment = (light) => ({
  ...only(['PATH', 'HOME', 'USER', 'TMPDIR', 'LANG', 'DEVELOPER_DIR']),
  ...(light && { SERVE_SIM_MAX_BITRATE: LIGHT_MBPS }),
});
/** what the process of the dictation gets: dictationEnvironment of server/app-port.ts */
const dictationEnvironment = (model) => ({
  ...only(['PATH', 'HOME', 'USERPROFILE', 'TMPDIR', 'TEMP', 'TMP', 'SystemRoot', 'LANG']),
  DICTATION_MODEL: model,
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
      if (message.t === 'simulatorHost') runSimulatorHost(message);
      else if (message.t === 'dictationHost') runDictationHost(message);
      else send(`${JSON.stringify(message)}\n`);
    },
    on: (_event, listener) => {
      listeners.push(listener);
      if (gone) queueMicrotask(() => tell(listener, { t: 'shutdown' }));
    },
  };
  const hear = (data) => { for (const listener of listeners) tell(listener, data); };

  /** the processes that run, by what they are: one sharp and one light simulator, one dictation */
  const hosts = new Map();
  const stopHost = (name) => {
    const host = hosts.get(name);
    // out of the list first: the end of a process asked to stop is not told
    hosts.delete(name);
    host?.kill();
  };
  const stopHosts = () => { for (const name of [...hosts.keys()]) stopHost(name); };
  /** `said`: where its stdout goes, 2 for the log */
  const runHost = (name, on, script, env, said, answer) => {
    stopHost(name);
    if (!on) return;
    if (gone) {
      queueMicrotask(() => answer(null));
      return;
    }
    // what it prints on stderr goes where the server's goes: the log
    const host = fork(path.join(path.dirname(process.argv[1]), script), [], { env, execArgv: ['--disable-sigusr1'], stdio: ['ignore', said, 2, 'ipc'] });
    hosts.set(name, host);
    const ended = () => {
      if (hosts.get(name) !== host) return;
      stopHost(name);
      answer(null);
    };
    host.once('message', (message) => { if (hosts.get(name) === host) answer(message.address); });
    host.on('error', ended);
    host.once('exit', ended);
  };
  const runSimulatorHost = ({ id, light, on }) => runHost(light ? 'light' : 'sharp', on, 'simulator-host.js', hostEnvironment(light), 2,
    (address) => hear({ t: 'simulatorHost', id, light, address }));
  // as the Electron app: its stdout is read by nobody, and its address is in no log
  const runDictationHost = ({ id, model, on }) => runHost('dictation', on, 'dictation-host.js', dictationEnvironment(model), 'ignore',
    (address) => hear({ t: 'dictationHost', id, address }));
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
