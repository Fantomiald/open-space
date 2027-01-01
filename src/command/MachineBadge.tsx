// The other computer a session runs on (src/state/machines.ts): its name beside the session, and since when it is out
// of reach (in the list, on a line of its own); in the thread, one line while it is. Nothing for a session of this computer.
import { t } from '../i18n/index.ts';
import { awaySince, reachOf, type Machine } from '../state/machines.ts';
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

/** The other computer in words, with since when it is out of reach: "Sur Studio, hors ligne depuis 14:02". */
export function machineText(machine: Machine) {
  const offline = offlineText(machine);
  const on = t.session.machine.on(machine.name);
  return offline ? `${on}, ${offline}` : on;
}

/** `since` false: the name alone, where the row has no room to say more; the hover still says it. */
export function MachineBadge({ session, since = true }: { session: Here; since?: boolean }) {
  const machine = useMachine(session);
  if (!machine) return null;
  const offline = offlineText(machine);
  return (
    <span className="cp-machine" data-away={offline !== null || undefined} title={machineText(machine)}>
      <MachineIcon /><span className="cp-machine__name">{machine.name}</span>
      {since && offline && <span className="cp-machine__since">{offline}</span>}
    </span>
  );
}

/** On a row of the list: its icon, its name on hover. */
export function MachineMark({ session }: { session: Here }) {
  const machine = useMachine(session);
  return machine ? <span className="cp-machine" title={machineText(machine)}><MachineIcon /></span> : null;
}

export function MachineOffline({ session }: { session: Here }) {
  const machine = useMachine(session);
  const offline = offlineText(machine);
  return machine && offline ? <span className="cp-list__offline">{machine.name}, {offline}</span> : null;
}

export function MachineAwayLine({ session }: { session: Here }) {
  const machine = useMachine(session);
  if (machine?.state !== 'offline') return null;
  return <p className="cp-machine-away" role="status"><MachineIcon /><span>{t.session.machine.away(machine.name)}</span></p>;
}

/** Which connection to the computer of a session this is: null while it is not reached (src/state/machines.ts reachOf). */
export const useReach = (machine: string | null | undefined) => useSessions((s) => reachOf(s, machine));

/** In a view of a session (files, changes, browser, terminal, branches): why it does not answer, while its machine is away. */
export function AwayNote({ machine, words = t.focus.machineAway, className = 'cp-panel-view__note' }: { machine: string | null | undefined; words?: (name: string) => string; className?: string }) {
  const reach = useReach(machine);
  const name = useSessions((s) => (machine ? (s.machines[machine]?.name ?? machine) : ''));
  return reach === null ? <p className={className} role="status">{words(name)}</p> : null;
}

/** The browser tab of a session: of its computer. A machine's stays there when it has no Chrome, and says why. */
export function useBrowserTab(machine: string | undefined) {
  const shown = useSessions((s) => !!machine || s.browserAvailable);
  const home = useSessions((s) => (machine ? s.machines[machine]?.home : undefined));
  const name = useSessions((s) => (machine ? (s.machines[machine]?.name ?? machine) : ''));
  return { shown, missing: home && !home.browserAvailable ? t.focus.machineNoChrome(name) : null };
}
