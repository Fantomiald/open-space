import { fork } from 'node:child_process';
import { appPort, type AppMessage, type AppNews } from './app-port.ts';
import { asJson, asString } from './json.ts';

export interface HelperHost {
  start(onGone: () => void): Promise<string>;
  stop(): void;
}

export interface HelperOptions {
  name: string;
  script: string;
  environment: () => NodeJS.ProcessEnv;
  timeoutMs: number;
  ask: (id: number, on: boolean) => AppMessage;
  hears: (news: AppNews) => { id: number; address: string | null } | null;
}

export function helperHost({ name, script, environment, timeoutMs, ask, hears }: HelperOptions): HelperHost {
  let stopHost = () => {};
  let last = 0;
  let heard: ((id: number, address: string | null) => void) | undefined;
  const stopped = () => new Error(`the ${name} stopped`);
  return {
    start: (onGone) => new Promise((resolve, reject) => {
      let current = true;
      const over = (error: Error) => { current = false; clearTimeout(timer); reject(error); };
      const gone = () => { if (!current) return; over(stopped()); onGone(); };
      const listening = (address: string) => { if (!current) return; clearTimeout(timer); resolve(address); };
      const timer = setTimeout(() => { stopHost(); reject(new Error(`the ${name} did not start`)); }, timeoutMs);
      if (appPort) {
        const port = appPort, id = ++last;
        if (!heard) port.on('message', ({ data }) => { const news = hears(data); if (news) heard?.(news.id, news.address); });
        heard = (from, address) => { if (from !== id) return; if (address) listening(address); else gone(); };
        stopHost = () => { if (!current) return; over(stopped()); port.postMessage(ask(id, false)); };
        port.postMessage(ask(id, true));
        return;
      }
      const child = fork(script, [], { env: environment(), stdio: ['ignore', 'ignore', 'ignore', 'ipc'] });
      child.once('message', (message) => listening(asString(asJson(message).address)));
      child.once('error', gone);
      child.once('exit', gone);
      stopHost = () => { if (!current) return; over(stopped()); child.kill(); };
    }),
    stop: () => stopHost(),
  };
}
