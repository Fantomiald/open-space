#!/usr/bin/env node
// A stand-in for the tailscale command: a computer signed in to a made-up tailnet. It keeps what `serve` was asked, by
// https port, in $HOME/served.json (the server's throwaway home), so that a test reads what the server did with it.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';

const NAME = 'box.tail0000.ts.net';
const file = path.join(process.env.HOME!, 'served.json');
const served = (existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : {}) as Record<string, string>;
const args = process.argv.slice(2);
const print = (value: object) => console.log(JSON.stringify(value));

if (args[0] === 'status') {
  print({ BackendState: 'Running', Self: { DNSName: `${NAME}.`, UserID: 1 }, User: { 1: { LoginName: 'Dev@example.com' } } });
} else if (args[0] === 'serve' && args[1] === 'status') {
  print({ Web: Object.fromEntries(Object.entries(served).map(([port, proxy]) => [`${NAME}:${port}`, { Handlers: { '/': { Proxy: proxy } } }])) });
} else if (args[0] === 'serve') {
  const port = args.find((arg) => arg.startsWith('--https='))!.slice('--https='.length);
  if (args.at(-1) === 'off') delete served[port];
  else served[port] = args.at(-1)!;
  writeFileSync(file, JSON.stringify(served));
}
