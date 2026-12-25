import type { LoggedEvent, OfficeEvent } from '../../shared/protocol.ts';

type Files = OfficeEvent & { k: 'files' };

export function lastSaid(log: readonly LoggedEvent[]): { text?: string; card?: Files } {
  const turn = log.slice(log.findLastIndex(({ ev }) => ev.k === 'start') + 1).map(({ ev }) => ev);
  const said = turn.findLast((ev) => ev.k === 'say' && ev.who === 'chef' && ev.text.trim() !== '');
  const card = turn.findLast((ev): ev is Files => ev.k === 'files' && !!ev.result);
  return { ...(said?.k === 'say' && { text: said.text }), ...(card && { card }) };
}
