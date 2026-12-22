// The other computer a session runs on (src/state/machines.ts): its name beside the session, and since when it is out
// of reach (in the list, on a line of its own); in the thread, one line while it is. Nothing for a session of this computer.
import { t } from '../i18n/index.ts';
import { awaySince, type Machine } from '../state/machines.ts';
import { useSessions } from '../state/sessions.ts';
import { MachineIcon } from './Icons.tsx';

type Here = { machine?: string };

const useMachine = ({ machine }: Here) => useSessions((s) => (machine ? s.machines[machine] : undefined));

/** How long it has been out of reach, in words; null while it is not. */
function offlineText(machine: Machine | undefined) {
  const since = awaySince(machine);
  if (since === null) return null;
  return since ? t.session.machine.offlineSince(since) : t.session.machine.offline;
}

/** `since` false: the name alone, where the row has no room to say more; the hover still says it. */
export function MachineBadge({ session, since = true }: { session: Here; since?: boolean }) {
  const machine = useMachine(session);
  if (!machine) return null;
  const offline = offlineText(machine);
  const on = t.session.machine.on(machine.name);
  return (
    <span className="cp-machine" data-away={offline !== null || undefined} title={offline ? `${on}, ${offline}` : on}>
      <MachineIcon /><span className="cp-machine__name">{machine.name}</span>
      {since && offline && <span className="cp-machine__since">{offline}</span>}
    </span>
  );
}

export function MachineOffline({ session }: { session: Here }) {
  const offline = offlineText(useMachine(session));
  return offline ? <span className="cp-list__line cp-list__offline">{offline}</span> : null;
}

export function MachineAwayLine({ session }: { session: Here }) {
  const machine = useMachine(session);
  if (machine?.state !== 'offline') return null;
  return <p className="cp-machine-away" role="status"><MachineIcon /><span>{t.session.machine.away(machine.name)}</span></p>;
}
