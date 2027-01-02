import { type ComponentType, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { t } from '../i18n/index.ts';
import { usePhone } from '../lib/phone.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { type FirstStep, firstStepsShown, followFirstSteps, readFirstSteps, sameFirstSteps } from '../state/first-steps.ts';
import { can, isDevice, isLimited } from '../state/scope.ts';
import { useSessions } from '../state/sessions.ts';
import { githubState, shownTools } from '../state/tools.ts';
import { useTourAsked } from '../state/tour-open.ts';
import { useReadyAgents } from './Accounts.tsx';
import { AgentIcon, AutomatonIcon, CheckIcon, ChevronRightIcon, CloseIcon, FolderIcon, ToolsIcon, PhoneIcon, PipelineIcon } from './Icons.tsx';
import { PictureField } from './PictureField.tsx';
import { useMedia } from '../lib/media.ts';

const KEY = 'first-steps';
const OVER_MS = 4000;
const LOW = '(max-height: 43.75rem)';
const GAP = 16;
const EDGE = 12;

const open = (act: (store: ReturnType<typeof useSessions.getState>) => void) => () => act(useSessions.getState());
const STEPS: Record<FirstStep, { icon: ComponentType; go: () => void }> = {
  agent: { icon: AgentIcon, go: open((store) => store.openSettings(true, 'accounts')) },
  folder: { icon: FolderIcon, go: open((store) => store.openNewSession({})) },
  tool: { icon: ToolsIcon, go: open((store) => store.openAddons('tools')) },
  pipeline: { icon: PipelineIcon, go: open((store) => store.openTeams(true)) },
  automation: { icon: AutomatonIcon, go: open((store) => store.openAutomata(true)) },
  phone: { icon: PhoneIcon, go: open((store) => store.openSettings(true, 'devices')) },
};

/** What can be done from here, and what of it already is; null until the server has said all of it. */
function useFacts(wanted: boolean): { offered: FirstStep[]; done: FirstStep[] } | null {
  const live = useSessions((s) => s.connection === 'live');
  const scope = useSessions((s) => s.scope);
  const claude = useSessions((s) => s.claude?.found !== false && s.claudeAccount?.loggedIn === true);
  const accounts = useSessions((s) => s.accounts.some((account) => !account.expired && account.id !== ''));
  const agents = useReadyAgents().length > 0;
  const sessions = useSessions((s) => Object.keys(s.sessions).length > 0);
  const tools = useSessions((s) => s.tools);
  const tooled = useSessions((s) => shownTools(s.tools, githubState(s.forges, s.preferences)).installed.length > 0);
  const launched = useSessions((s) => s.teams.runs.length > 0);
  const scheduled = useSessions((s) => s.triggers.triggers.length > 0);
  const linked = useSessions((s) => s.devices.devices.length > 0);
  const reads = can(scope, 'tools');
  useEffect(() => { if (wanted && live && reads) useSessions.getState().send({ t: 'tools', list: true }); }, [wanted, live, reads]);
  return useMemo(() => {
    if (!live || (reads && !tools)) return null;
    const all: [FirstStep, boolean, boolean][] = [
      ['agent', !isLimited(scope), claude || accounts || agents],
      ['folder', can(scope, 'create'), sessions],
      ['tool', reads, tooled],
      ['pipeline', can(scope, 'launchTeam'), launched],
      ['automation', can(scope, 'saveTrigger'), scheduled],
      ['phone', !isDevice(scope), linked],
    ];
    return { offered: all.filter((each) => each[1]).map((each) => each[0]), done: all.filter((each) => each[1] && each[2]).map((each) => each[0]) };
  }, [live, reads, tools, scope, claude, accounts, agents, sessions, tooled, launched, scheduled, linked]);
}

/** What is left to set up, at the foot of the list of sessions: each step is checked by what there is, not by a click. */
export function FirstSteps() {
  const phone = usePhone();
  const low = useMedia(LOW);
  const [kept, setKept] = useState(() => readFirstSteps(readPreference(KEY, null)));
  const asked = useTourAsked((s) => s.firstSteps);
  const answered = useRef(asked);
  const [byHand, setByHand] = useState(false);
  const [unfolded, setUnfolded] = useState(false);
  const facts = useFacts(!phone && !kept?.closed);
  const [pointed, setPointed] = useState<{ step: FirstStep; row: DOMRect } | null>(null);
  const save = useCallback((next: NonNullable<typeof kept>) => { writePreference(KEY, next); setKept(next); }, []);
  const close = useCallback(() => { setByHand(false); setPointed(null); save({ done: kept?.done ?? [], closed: true }); }, [kept, save]);

  useEffect(() => {
    if (answered.current === asked) return;
    answered.current = asked;
    setByHand(true);
    setUnfolded(true);
    save({ done: kept?.done ?? [], closed: false });
  }, [asked, kept, save]);
  useEffect(() => {
    if (phone || !facts || kept?.closed) return;
    const next = followFirstSteps(kept, facts.offered, facts.done);
    if (!sameFirstSteps(kept, next)) save(next);
  }, [phone, facts, kept, save]);

  const shown = phone || !facts ? null : firstStepsShown(kept, facts.offered);
  const over = !!shown?.over && !byHand;
  useEffect(() => {
    if (!over) return;
    const timer = window.setTimeout(close, OVER_MS);
    return () => window.clearTimeout(timer);
  }, [over, close]);

  if (!shown) return null;
  const words = t.tour.first;
  const folded = low && !unfolded;
  const done = shown.steps.filter((each) => each.done).length;
  const head = <><b>{words.title}</b><span>{words.count(done, shown.steps.length)}</span></>;
  return (
    <section className="cp-first" aria-label={words.title} data-folded={folded || undefined}>
      <header>
        {low ? <button type="button" className="cp-first__fold" aria-expanded={!folded} onClick={() => setUnfolded(folded)}>{head}</button> : <div className="cp-first__fold">{head}</div>}
        <button type="button" className="cp-icon-button" aria-label={words.hide} title={words.hide} onClick={close}><CloseIcon /></button>
      </header>
      {over ? <p className="cp-first__over" role="status"><i><CheckIcon /></i>{words.over}</p> : !folded && (
        <ul onPointerLeave={() => setPointed(null)}>
          {shown.steps.map(({ step, done: ready }) => {
            const point = (element: HTMLElement) => setPointed({ step, row: element.getBoundingClientRect() });
            return (
              <li key={step} data-done={ready || undefined}>
                {ready ? <span onPointerEnter={() => setPointed(null)}><i><CheckIcon /></i>{words.steps[step].title}<span className="cp-sr-only">, {words.done}</span></span> : (
                  <button type="button" onPointerEnter={(event) => { if (event.pointerType !== 'touch') point(event.currentTarget); }} onFocus={(event) => { if (event.target.matches(':focus-visible')) point(event.currentTarget); }} onBlur={() => setPointed(null)} onClick={() => { setPointed(null); STEPS[step].go(); }}>
                    <i />{words.steps[step].title}<ChevronRightIcon />
                  </button>
                )}
              </li>
            );
          })}
        </ul>
      )}
      {pointed && !over && <StepCard key={pointed.step} step={pointed.step} row={pointed.row} />}
    </section>
  );
}

/** What a step leads to, beside the list while it is pointed at. */
function StepCard({ step, row }: { step: FirstStep; row: DOMRect }) {
  const box = useRef<HTMLDivElement>(null);
  const { icon: Icon } = STEPS[step];
  const { title, text } = t.tour.first.steps[step];
  useLayoutEffect(() => {
    const element = box.current;
    if (!element) return;
    element.showPopover();
    element.style.left = `${Math.min(row.right + GAP, innerWidth - element.offsetWidth - EDGE)}px`;
    element.style.top = `${Math.max(EDGE, Math.min(row.top + row.height / 2 - element.offsetHeight / 2, innerHeight - element.offsetHeight - EDGE))}px`;
  }, [row]);
  return createPortal(
    <div ref={box} popover="manual" className="cp-first-card" aria-hidden="true">
      <div className="cp-first-card__picture"><PictureField seed={23} drawing around={44} /><span><Icon /></span></div>
      <b>{title}</b><p>{text}</p>
    </div>,
    document.querySelector('.cp-app') ?? document.body,
  );
}
