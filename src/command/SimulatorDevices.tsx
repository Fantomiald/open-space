import type { ReactNode } from 'react';
import type { SimulatorApp } from '../../shared/simulator-app.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { CloseIcon, PlusIcon } from './Icons.tsx';
import { Segmented } from './Segmented.tsx';
import { Tool } from './SimulatorApp.tsx';

export const nameTag = (id: string) => `simulator-device-${id}`;

/** Over the devices of a session: how many, whether a gesture on one is made on all, and one more. */
export function SeveralBar({ count, drives, together, onTogether, onAdd }: { count: number; drives: boolean; together: boolean; onTogether: (together: boolean) => void; onAdd?: () => void }) {
  const words = t.session.simulator.several;
  return (
    <header className="cp-panel-view__head cp-browser__bar cp-sim__app cp-sim__several">
      <strong>{words.count(count)}</strong>
      {drives && (
        <div className="cp-sim__tools">
          <Segmented label={words.gestures} value={together ? 'together' : 'apart'} onChange={(value) => onTogether(value === 'together')} items={[{ key: 'apart', label: words.apart }, { key: 'together', label: words.together }]} />
          {onAdd && <Tooltip text={words.add}><button type="button" className="cp-button" aria-label={words.add} onClick={onAdd}><PlusIcon /><span>{words.addShort}</span></button></Tooltip>}
        </div>
      )}
    </header>
  );
}

/** The devices in a row, each with its name: the one touched, typed in or named last is the one the bars are about. One alone goes without its name, in the same row: nothing is drawn anew when another comes. */
export function SideBySide({ ids, current, owner, app, drives, onCurrent, onRemoved, children }: {
  ids: readonly string[]; current: string; owner: string; app?: SimulatorApp; drives: boolean; onCurrent: (id: string) => void; onRemoved: () => void; children: (id: string) => ReactNode;
}) {
  return (
    <ul className="cp-sim__row" data-alone={ids.length < 2 || undefined}>
      {ids.map((id) => (
        <Beside key={id} id={id} alone={ids.length < 2} current={id === current} owner={owner} app={app} drives={drives} onCurrent={() => onCurrent(id)} onRemoved={onRemoved}>{children(id)}</Beside>
      ))}
    </ul>
  );
}

function Beside({ id, alone, current, owner, app, drives, onCurrent, onRemoved, children }: { id: string; alone: boolean; current: boolean; owner: string; app?: SimulatorApp; drives: boolean; onCurrent: () => void; onRemoved: () => void; children: ReactNode }) {
  const words = t.session.simulator.several;
  const simulator = useSessions((s) => s.simulators[id]);
  const send = useSessions((s) => s.send);
  if (!simulator) return null;
  const own = id === owner;
  const there = own ? (app && ['running', 'crashed', 'stopped'].includes(app.phase) ? app.phase as 'running' | 'crashed' | 'stopped' : undefined) : app?.beside[simulator.udid];
  const state = app && (there ? words.app[there] : words.none);
  const remove = () => {
    send({ t: 'simulator', sessionId: id, action: { kind: 'stop' } });
    onRemoved();
  };
  return (
    <li data-family={simulator.family} onPointerDownCapture={current ? undefined : onCurrent} onFocusCapture={current ? undefined : onCurrent}>
      {children}
      {!alone && (
        <footer>
          <button type="button" id={nameTag(id)} className="cp-sim__name-tag" aria-pressed={current} title={[simulator.name, simulator.version, state].filter(Boolean).join(' · ')} onClick={onCurrent}>
            <i aria-hidden="true" /><strong>{simulator.name}</strong>{state && <small data-failed={there === 'failed' || there === 'crashed' || undefined}>{state}</small>}
          </button>
          {drives && !own && <Tool label={words.remove(simulator.name)} icon={<CloseIcon />} onClick={remove} />}
        </footer>
      )}
    </li>
  );
}
