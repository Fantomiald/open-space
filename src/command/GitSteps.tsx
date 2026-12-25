import { createContext, use, useCallback, useRef, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { DEFAULT_PILOT_OPTIONS, PILOT_OPTIONS, type PilotOption } from '../../shared/git.ts';
import type { LoggedEvent, PullRequestLink, SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { prKey, useGit, type GitPlace } from '../state/git.ts';
import { lastActions, type GitFlow, type GitStatus, type GitStep } from '../state/git-steps.ts';
import { actionName } from '../state/feed.ts';
import { useSessions } from '../state/sessions.ts';
import { Fibre } from './Fibre.tsx';
import { toastFailure } from './GitParts.tsx';
import { CheckIcon, ChevronDownIcon } from './Icons.tsx';
import { Switch } from './Switch.tsx';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';

const NO_EVENTS: readonly LoggedEvent[] = [];

export const GitFootContext = createContext<HTMLElement | null>(null);

export function Foot({ children }: { children: ReactNode }) {
  const place = use(GitFootContext);
  return place && createPortal(<footer className="cp-git__send">{children}</footer>, place);
}

export function statusWords(status: GitStatus): readonly [string, string] {
  const words = t.git.status;
  const pair = (found: readonly string[]): readonly [string, string] => [found[0] ?? '', found[1] ?? ''];
  switch (status.kind) {
    case 'stopped': { const [title, why] = pair(words.stopped[status.why]); return [title, status.problem?.split('\n')[0] || why]; }
    case 'conflict': case 'elsewhere': return pair(words[status.kind](status.base));
    case 'asks': return pair(words.asks(status.who));
    case 'checking': return pair(words.checking(status.done, status.total));
    case 'waiting': return pair(words.waiting(status.names, status.asked));
    case 'ready': return pair(words.ready(status.approved));
    case 'files': case 'unpushed': case 'conflicts': case 'found': case 'fixing': case 'decide': case 'comments': case 'red': return pair(words[status.kind](status.count));
    default: return pair(words[status.kind]);
  }
}

export interface StepView { key: GitStep; note?: ReactNode; content: () => ReactNode }

export function Timeline({ flow, status, steps, open, onOpen, reachable, done, live }: { flow: GitFlow; status: ReactNode; steps: readonly StepView[]; open: GitStep | null; onOpen: (step: GitStep | null) => void; reachable: (step: GitStep) => boolean; done: (step: GitStep) => boolean; live: ReactNode }) {
  return (
    <div className="cp-git-steps" data-auto={flow.auto || undefined} data-tone={flow.auto && !flow.driving ? flow.tone === 'idle' ? 'work' : flow.tone : 'work'} role="group" aria-label={t.git.steps.label}>
      <span className="cp-git-fibre" data-busy={flow.driving || undefined} aria-hidden="true"><i /></span>
      {status}
      {steps.map(({ key, note, content }) => {
        const now = key === flow.step && !flow.over, finished = done(key), shown = open === key && reachable(key);
        return (
          <section key={key} className="cp-git-step" data-now={now || undefined} data-done={finished || undefined} data-busy={(now && flow.busy) || undefined} data-tone={now ? flow.tone : undefined}>
            <span className="cp-git-step__mark">{finished ? <CheckIcon /> : now && flow.busy ? <Fibre /> : null}</span>
            <div className="cp-git-step__body">
              <button type="button" className="cp-git-step__head" aria-expanded={reachable(key) ? shown : undefined} aria-current={now ? 'step' : undefined} disabled={!reachable(key)} onClick={() => onOpen(shown ? null : key)}><b>{t.git.steps[key]}</b>{note && <span>{note}</span>}</button>
              {shown && <div className="cp-git-step__content">{content()}{now && live}</div>}
            </div>
          </section>
        );
      })}
    </div>
  );
}

export function LiveLog({ sessionId }: { sessionId: string }) {
  const actions = lastActions(useSessions((s) => s.logs[sessionId]) ?? NO_EVENTS);
  if (!actions.length) return null;
  return <ul className="cp-git-live">{actions.map((action) => <li key={action.id}><b>{actionName(action.tool)}</b><code>{action.detail}</code></li>)}</ul>;
}

export function useAutopilot(session: SessionInfo, place: GitPlace | undefined, link: PullRequestLink | undefined, flow: GitFlow | null) {
  const pilot = useGit((s) => (link ? s.prs[prKey(session.id, link.url)]?.pilot : undefined));
  const { act, actPr } = useGit.getState(), root = place?.repo?.root;
  const turn = async (on: boolean) => {
    if (link) toastFailure(await actPr(session.id, link.url, { kind: 'mode', mode: on ? 'auto' : 'manual' }));
    else if (root) toastFailure(await act(session.id, { kind: 'fly', root, on }));
  };
  const choose = async (option: PilotOption, on: boolean) => {
    if (link) toastFailure(await actPr(session.id, link.url, { kind: 'option', option, on }));
    else if (root) toastFailure(await act(session.id, { kind: 'flyOption', root, option, on }));
  };
  return { on: !!flow?.auto, options: (link ? pilot?.options : place?.repo?.options) ?? DEFAULT_PILOT_OPTIONS, turn, choose };
}
export type AutopilotControl = ReturnType<typeof useAutopilot>;

export function AutopilotSwitch({ control }: { control: AutopilotControl }) {
  const words = t.git.autopilot;
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLSpanElement>(null), menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu);
  return (
    <span ref={box} className="cp-git-auto" data-on={control.on || undefined}>
      <button type="button" className="cp-git-auto__name" aria-haspopup="dialog" aria-expanded={open} title={words.settings} onClick={() => setOpen(!open)}>{words.name}<ChevronDownIcon /></button>
      <Switch label={words.name} checked={control.on} onChange={(on) => { void control.turn(on); }} />
      {open && (
        <div ref={menu} className="cp-detail__menu cp-git-auto__menu" popover="manual" role="dialog" aria-label={words.settings}>
          {PILOT_OPTIONS.map((option) => <div key={option} className="cp-git__option"><span>{words.options[option]}</span><Switch label={words.options[option]} checked={control.options[option]} onChange={(on) => { void control.choose(option, on); }} /></div>)}
          <p>{words.limits}</p>
        </div>
      )}
    </span>
  );
}
