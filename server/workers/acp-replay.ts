import { readFileSync } from 'node:fs';
import type { AnyMessage } from '@agentclientprotocol/sdk';
import type { AcpTransport } from './acp.ts';

type Message = Record<string, unknown>;

export function replay(fixture: string) {
  const lines = readFileSync(new URL(`../fixtures/${fixture}`, import.meta.url), 'utf8').trim().split('\n').map((line) => JSON.parse(line) as { dir: 'in' | 'out'; msg: Message });
  const sent: Message[] = [];
  const answers: Message[] = [];
  const inbox: Message[] = [];
  let wake: (() => void) | null = null;
  let push: (message: Message) => void = () => {};
  const readable = new ReadableStream<AnyMessage>({ start: (controller) => { push = (message) => { try { controller.enqueue(message as AnyMessage); } catch {} }; } });
  const writable = new WritableStream<AnyMessage>({
    write: (message) => {
      sent.push(message as Message);
      inbox.push(message as Message);
      wake?.();
      wake = null;
    },
  });
  const next = async (): Promise<Message> => {
    while (!inbox.length) await new Promise<void>((resolve) => { wake = resolve; });
    return inbox.shift() as Message;
  };
  let exit: (why: string) => void = () => {};
  const exited = new Promise<string>((resolve) => { exit = resolve; });
  const ids = new Map<unknown, unknown>();
  const play = async () => {
    for (const { dir, msg } of lines) {
      if (dir === 'in') {
        push('method' in msg || !('id' in msg) ? msg : { ...msg, id: ids.get(msg.id) });
        await new Promise((resolve) => setImmediate(resolve));
        continue;
      }
      if (typeof msg.method !== 'string') {
        let answer = await next();
        while ('method' in answer) answer = await next();
        answers.push(answer);
        continue;
      }
      const notification = !('id' in msg);
      let request = await next();
      while (notification ? request.method !== msg.method || 'id' in request : !('id' in request && 'method' in request)) request = await next();
      if (notification) continue;
      if (request.method !== msg.method) {
        push({ jsonrpc: '2.0', id: request.id, error: { code: -32603, message: `replay expected ${msg.method}, got ${String(request.method)}` } });
        return;
      }
      if ('id' in msg) ids.set(msg.id, request.id);
    }
  };
  void play();
  const transport: AcpTransport = { stream: { readable, writable }, exited, kill: () => exit('killed') };
  return { transport, sent, answers };
}
