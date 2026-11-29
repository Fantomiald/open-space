// The daemon's local port: what a session connects to on 127.0.0.1 (the open-space MCP server) goes to the hub as
// relay frames, which the hub pipes to its own port. Only while a hub is attached: otherwise a connection is closed at once.
import { readFileSync, writeFileSync } from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import { MAX_RELAY_STREAMS } from '../shared/agent-protocol.ts';

const CHUNK_BYTES = 64 * 1024;

export interface RelayLink {
  /** whether a hub is attached now */
  attached(): boolean;
  send(frame: { t: 'relayOpen'; cid: number } | { t: 'relayData'; cid: number; data: string } | { t: 'relayEnd'; cid: number }): void;
}

export interface Relay {
  port: number;
  /** what the hub sends for a stream */
  data(cid: number, base64: string): void;
  end(cid: number): void;
  /** the hub left: every stream goes */
  dropAll(): void;
  close(): Promise<void>;
}

function listen(server: net.Server, port: number): Promise<number> {
  return new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, '127.0.0.1', () => {
      server.off('error', reject);
      resolve((server.address() as net.AddressInfo).port);
    });
  });
}

/** Listens on the port saved in `dir`/relay-port when it is free (the sessions' MCP config keeps it), else on a new one, saved. */
export async function startRelay(dir: string, link: RelayLink): Promise<Relay> {
  const streams = new Map<number, net.Socket>();
  let next = 0;
  const server = net.createServer((socket) => {
    if (!link.attached() || streams.size >= MAX_RELAY_STREAMS) { socket.destroy(); return; }
    const cid = ++next;
    streams.set(cid, socket);
    link.send({ t: 'relayOpen', cid });
    socket.on('data', (chunk: Buffer) => {
      for (let start = 0; start < chunk.length; start += CHUNK_BYTES) link.send({ t: 'relayData', cid, data: chunk.subarray(start, start + CHUNK_BYTES).toString('base64') });
    });
    socket.on('error', () => {});
    socket.on('close', () => {
      if (streams.delete(cid) && link.attached()) link.send({ t: 'relayEnd', cid });
    });
  });
  const file = path.join(dir, 'relay-port');
  let saved = 0;
  try { saved = Number(readFileSync(file, 'utf8').trim()); } catch { /* none yet */ }
  let port: number;
  try {
    port = await listen(server, Number.isInteger(saved) && saved > 0 && saved < 65536 ? saved : 0);
  } catch {
    port = await listen(server, 0);
  }
  if (port !== saved) writeFileSync(file, String(port), { mode: 0o600 });
  const dropAll = () => {
    const all = [...streams.values()];
    streams.clear();
    for (const socket of all) socket.destroy();
  };
  return {
    port,
    data(cid, base64) { streams.get(cid)?.write(Buffer.from(base64, 'base64')); },
    end(cid) { streams.get(cid)?.end(); },
    dropAll,
    close() {
      dropAll();
      return new Promise((resolve) => server.close(() => resolve()));
    },
  };
}
