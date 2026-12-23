// One request to a connected tool (server/connections.ts), with its token: renewed once when the tool refuses it, and the
// connection told lost when it refuses that one too. Shared by the sessions' relay and by Open Space's own calls.
import type { Connections } from './connections.ts';

export type Unreached = 'signedOut' | 'unreachable';

/** What the tool answered `send`, or why it was not reached; throws nothing. */
export async function reach(connections: Connections, connection: string, send: (token: string | null) => Promise<Response>): Promise<Response | Unreached> {
  const held = await connections.tokenOf(connection);
  if (!held) return 'signedOut';
  let answer: Response;
  try {
    answer = await send(held.token);
    if (answer.status === 401) {
      const challenge = answer.headers.get('www-authenticate') ?? '';
      await answer.body?.cancel();
      const again = await connections.tokenOf(connection, held.token ?? '');
      // the service did not renew it, but did not refuse either: it may next time
      if (again && again.token === held.token) return 'unreachable';
      if (again) answer = await send(again.token);
      if (!again || answer.status === 401) {
        await answer.body?.cancel().catch(() => {});
        connections.lost({ id: connection }, again ? again.token : held.token, challenge);
        return 'signedOut';
      }
    }
  } catch { return 'unreachable'; }
  // a tool that moved: its token does not follow it
  if (answer.status >= 300 && answer.status < 400) { await answer.body?.cancel(); return 'unreachable'; }
  return answer;
}
