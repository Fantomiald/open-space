import { useCallback, useEffect, useRef, useState } from 'react';
import type { BackgroundTask } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { backgroundLabel } from '../state/labels.ts';
import { useSessions } from '../state/sessions.ts';
import { TerminalIcon } from './Icons.tsx';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';

export function BackgroundTasks({ sessionId, tasks }: { sessionId: string; tasks: readonly BackgroundTask[] }) {
  const send = useSessions((s) => s.send);
  const words = t.session.background;
  const [open, setOpen] = useState(false);
  const [stopping, setStopping] = useState<ReadonlySet<string>>(new Set());
  const box = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLUListElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, button, panel);
  useEffect(() => { if (!open) setStopping(new Set()); }, [open]);
  const label = backgroundLabel(tasks);

  const stop = (taskId: string) => {
    setStopping(new Set([...stopping, taskId]));
    send({ t: 'stopTask', sessionId, taskId });
  };

  return (
    <div className="cp-background" ref={box}>
      <button ref={button} type="button" className="cp-changes-chip" aria-expanded={open} aria-haspopup="true" aria-label={label} title={words.title} onClick={() => setOpen(!open)}>
        <TerminalIcon /><span className="cp-detail__chip-label">{words.listLabel}</span><span className="cp-background__label cp-detail__chip-count">{tasks.length}</span>
      </button>
      {open && (
        <ul ref={panel} className="cp-background__panel" popover="manual" aria-label={words.listLabel}>
          {tasks.map((task) => (
            <li key={task.id} className="cp-background__task">
              <span className="cp-background__kind">{words.kinds[task.kind ?? 'other']}</span>
              <span className="cp-background__description" title={task.description}>{task.description}</span>
              <button
                type="button" className="cp-button" data-size="small" disabled={stopping.has(task.id)}
                title={words.stopTitle(task.description)} onClick={() => stop(task.id)}
              >
                {words.stop}
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
