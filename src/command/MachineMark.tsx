import type { SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { stateLabel } from '../state/labels.ts';
import { useSessionMachine } from '../state/machines.ts';
import type { AttentionKind } from '../state/queue.ts';
import { MachineIcon } from './Icons.tsx';

/** The machine a session runs on, by name, beside its folder; in red while the machine does not answer. Nothing for a session of this computer. */
export function MachineMark({ session }: { session: SessionInfo }) {
  const machine = useSessionMachine(session);
  if (!machine) return null;
  const words = t.machines.session;
  return (
    <span className="cp-machine-mark" data-online={machine.online} title={machine.online ? words.onTitle(machine.name) : words.offlineTitle(machine.name)}>
      <MachineIcon />{machine.name}
    </span>
  );
}

/** What a session is doing in words; while its machine does not answer, that (its sessions go on there, what they did shows when it is back). */
export function StateText({ session, kind }: { session: SessionInfo; kind: AttentionKind | null }) {
  const machine = useSessionMachine(session);
  return <>{machine && !machine.online ? t.machines.session.offline : stateLabel(session, kind)}</>;
}
