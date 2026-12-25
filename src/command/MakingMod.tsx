import { useLayoutEffect, useRef, useState } from 'react';
import type { ModInfo } from '../../shared/mods.ts';
import { t } from '../i18n/index.ts';
import { formatElapsed, roundedMinutes } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { askedBy, paceOf, type Making } from '../state/mod-making.ts';
import { useSessions } from '../state/sessions.ts';
import { CheckIcon, CloseIcon } from './Icons.tsx';
import { ModLogo } from './ModLogo.tsx';
import { useCan } from './useCan.ts';
import { useModPage } from './useModPage.tsx';

const GHOST_ROWS = [0, 1, 2, 3];

export function MakingMod({ mod, making: { step, state, session }, usual }: { mod: ModInfo; making: Making; usual: number | null }) {
  const now = useNow(1000);
  const removes = useCan('deleteMod');
  const [cancelling, setCancelling] = useState(false);
  const words = t.addons.mods.making;
  const request = mod.making?.request ?? mod.name;
  const elapsed = now - (mod.making?.at ?? now);
  const pace = paceOf(step, elapsed, usual);
  const said = session?.lastMessage.split('\n').find((line) => line.trim());
  const question = state === 'asking' && session ? askedBy(session) : null;
  const line = state === 'stopped' ? words.stopped : question ?? said ?? words.doing[step];
  const time = state === 'asking' && session ? words.paused(formatElapsed(now - session.stateSince))
    : state === 'stopped' ? null
    : `${formatElapsed(elapsed)} · ${pace === 'usual' && usual !== null ? words.usual(roundedMinutes(usual)) : pace === 'usual' ? words.usually : words[pace]}`;
  const { deleteMod, send, setView, show } = useSessions.getState();
  const follow = () => { if (session) { setView('focus'); show(session.id); } };
  const cancel = () => {
    if (session) send({ t: 'close', sessionId: session.id });
    deleteMod(mod.id);
  };
  return (
    <li className="cp-making" data-state={state} onPointerLeave={() => setCancelling(false)}>
      {mod.making?.written ? <Preview mod={mod} /> : <Ghost />}
      <div className="cp-making__body">
        <div className="cp-making__who">
          <ModLogo official={null} icon={mod.icon} chosen={mod.logo} />
          <span className="cp-tool__text"><strong title={request}>{request}</strong><small title={line}>{line}</small></span>
          {removes && (cancelling
            ? <button type="button" className="cp-button" data-variant="danger" onClick={cancel}>{words.confirmCancel}</button>
            : <button type="button" className="cp-icon-button" aria-label={words.cancel} title={words.cancel} onClick={() => setCancelling(true)}><CloseIcon /></button>)}
        </div>
        <ol className="cp-making__steps">
          {words.steps.map((name, index) => (
            <li key={name} data-step={index < step ? 'done' : index === step ? 'now' : 'next'} aria-current={index === step ? 'step' : undefined}>
              <i /><span>{index < step && <CheckIcon />}{name}</span>
            </li>
          ))}
        </ol>
        <footer>
          <span>{time}</span>
          {session && <button type="button" className="cp-button" data-variant={state === 'asking' ? 'primary' : undefined} onClick={follow}>{state === 'asking' ? words.reply : state === 'stopped' ? t.addons.mods.describe.see : words.follow}</button>}
        </footer>
      </div>
    </li>
  );
}

function Ghost() {
  return (
    <div className="cp-making__shot" data-ghost aria-hidden="true">
      <div><i /><i data-pill /></div>
      {GHOST_ROWS.map((row) => <div key={row}><i data-dot /><span><i /><i /></span><i data-pill /></div>)}
    </div>
  );
}

function Preview({ mod }: { mod: ModInfo }) {
  const { page } = useModPage(mod, false);
  const box = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const element = box.current;
    if (!element) return;
    const fit = () => {
      const scale = Math.min(1, element.clientWidth / mod.width);
      element.style.setProperty('--shot-scale', String(scale));
      element.style.setProperty('--shot-width', `${element.clientWidth / scale}px`);
      element.style.setProperty('--shot-height', `${element.clientHeight / scale}px`);
    };
    const watcher = new ResizeObserver(fit);
    watcher.observe(element);
    fit();
    return () => watcher.disconnect();
  }, [mod.width]);
  return <div ref={box} className="cp-making__shot" inert>{page}</div>;
}
