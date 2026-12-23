// Loaded into the laptop's server only (--import). The name of the machine goes to the port its container publishes, so
// the product has no hook for the lab. The Tailscale of this computer is not to be found: switching on the phone access
// of this throwaway server would otherwise run the real one.
import fs from 'node:fs';
import { syncBuiltinESMExports } from 'node:module';
import path from 'node:path';
import tls from 'node:tls';

const { LAB_NAME: name, LAB_PORT: port } = process.env;

const connect = tls.connect as (...args: unknown[]) => tls.TLSSocket;
tls.connect = ((first: unknown, ...rest: unknown[]) => {
  const options = first as { host?: string };
  return connect(options.host === name ? { ...options, host: '127.0.0.1', port: Number(port) } : first, ...rest);
}) as typeof tls.connect;

const exists = fs.existsSync;
fs.existsSync = (file) => !/^tailscale(\.exe)?$/i.test(path.basename(String(file))) && exists(file);
syncBuiltinESMExports();
