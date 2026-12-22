// The other computer a session runs on (src/state/machines.ts): its name beside the session, and since when it is out
// of reach; in the thread, one line while it is. Nothing for a session of this computer.
import { t } from '../i18n/index.ts';
import { awaySince } from '../state/machines.ts';
import { useSessions } from '../state/sessions.ts';
import { MachineIcon } from './Icons.tsx';

type Here = { machine?: string };

const useMachine = ({ machine }: Here) => useSessions((s) => (machine ? s.machines[machine] : undefined));

export function MachineBadge({ session }: { session: Here }) {
  const machine = useMachine(session);
  if (!machine) return null;
  const words = t.session.machine;
  const since = awaySince(machine);
  return (
    <span className="cp-machine" data-away={since !== null || undefined} title={words.on(machine.name)}>
      <MachineIcon /><span className="cp-machine__name">{machine.name}</span>
      {since !== null && <span className="cp-machine__since">{since ? words.offlineSince(since) : words.offline}</span>}
    </span>
  );
}

export function MachineAwayLine({ session }: { session: Here }) {
  const machine = useMachine(session);
  if (machine?.state !== 'offline') return null;
  return <p className="cp-machine-away" role="status"><MachineIcon /><span>{t.session.machine.away(machine.name)}</span></p>;
}
