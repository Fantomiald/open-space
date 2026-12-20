import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n/index.ts';
import { CheckIcon, StartingIcon, FailedIcon } from './Icons.tsx';
import type { SaveStatus } from './useAutosave.ts';

const SAVED_SHOWN_MS = 2000;

/** Where an editor saved by itself stands: saved, about to be, or why it cannot be. */
export function SaveNote({ status }: { status: SaveStatus }) {
  const before = useRef(status.state);
  const [fresh, setFresh] = useState(false);
  useEffect(() => {
    const was = before.current;
    before.current = status.state;
    if (status.state !== 'saved' || was === 'saved') return;
    setFresh(true);
    const timer = setTimeout(() => setFresh(false), SAVED_SHOWN_MS);
    return () => clearTimeout(timer);
  }, [status.state]);
  const text = status.state === 'blocked' ? status.problem : status.state === 'pending' ? t.common.save.pending : t.common.save.saved;
  return (
    <p className="cp-save-note" data-state={status.state} data-fresh={fresh || undefined} role="status" aria-live="polite" title={text}>
      {status.state === 'blocked' ? <FailedIcon /> : status.state === 'pending' ? <StartingIcon /> : <CheckIcon />}
      <span className={status.state === 'blocked' ? undefined : 'cp-sr-only'}>{text}</span>
    </p>
  );
}
