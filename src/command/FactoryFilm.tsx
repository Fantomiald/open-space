import type { CSSProperties, ReactNode } from 'react';
import { t } from '../i18n/index.ts';
import { DELIVERED, FACTORY, factoryPlan, GO, NIGHT_FILM, nightComes, nightPlan, PARTS, type Role, type Said, WRITTEN } from '../state/page-tour.ts';
import { drawLive, LIVE_SIZES } from '../state/team-live.ts';
import { AgentMark } from './AgentMark.tsx';
import { Climb, Film } from './Film.tsx';
import { CheckIcon, CursorIcon, PullRequestIcon, RestIcon, TodoIcon, WakeIcon } from './Icons.tsx';
import { LiveFlow } from './LiveFlow.tsx';
import { ToolMark } from './ToolLogo.tsx';

const NOTHING = () => {};
const MIDDLE = 260;
const TAKERS: readonly Role[] = ['screen', 'server', 'review'];

const said = (role: Role, what: Said | null) => {
  const words = t.tour.scene;
  const { name, job, says } = words.roles[role];
  return { name, role: job, says: what === null ? '' : typeof what === 'number' ? says[what] : words[what] };
};

export function FactoryFilm({ step }: { step: number }) {
  return step < FACTORY.length ? <Film plan={FACTORY[step]}>{(now) => <FactoryLine step={step} now={now} />}</Film> : <Film plan={NIGHT_FILM}>{(now) => <Night now={now} />}</Film>;
}

/** The agents under the ticket: the cards keep their place, whatever comes beside them. */
function FactoryLine({ step, now }: { step: number; now: number }) {
  const plan = factoryPlan(step, now, said);
  const { width, height } = drawLive(plan, 'tour');
  const { width: card, across } = LIVE_SIZES.tour;
  const most = Math.max(0, ...plan.steps.map((agents) => agents.length));
  const left = MIDDLE - (most * card + (most - 1) * across) / 2;
  return (
    <>
      {step === 0 && <Request now={now} />}
      {most > 0 && <div className="cp-film__flow" data-pressed={step === 3 && now === GO.press ? true : undefined} style={{ '--film-left': `${left}px`, '--film-width': `${width}px`, '--film-height': `${height}px` } as CSSProperties}><LiveFlow size="tour" plan={plan} onGo={NOTHING} /></div>}
      {step === 1 && WRITTEN.map(({ role, at, over, lines }) => now >= at && <p key={role} className="cp-film__lines" data-role={role}>+<Climb to={lines} at={at} over={over} /></p>)}
      {step === 3 && <Shipped now={now} />}
    </>
  );
}

function Request({ now }: { now: number }) {
  const words = t.tour.scene;
  return (
    <>
      <div className="cp-film__request"><span className="cp-film__tile"><ToolMark id="linear" small /></span><p><b>{words.request}</b><span>{words.ticket}</span></p></div>
      {now > 0 && <i className="cp-film__drop" />}
      <ul className="cp-film__parts">
        {words.parts.map((part, at) => now >= PARTS.come[at] && (
          <li key={part} data-taken={now >= PARTS.taken[at] || undefined}>
            {now >= PARTS.taken[at] ? <CheckIcon /> : <TodoIcon />}<span>{part}</span>
            {now >= PARTS.taken[at] && <em><AgentMark name={words.roles[TAKERS[at]].name} about={[TAKERS[at]]} size="sm" />{words.roles[TAKERS[at]].name}</em>}
          </li>
        ))}
      </ul>
    </>
  );
}

function Shipped({ now }: { now: number }) {
  const words = t.tour.scene;
  return (
    <>
      {now >= GO.hand && now < GO.shipped && <span className="cp-film__hand"><CursorIcon /></span>}
      {now >= GO.shipped && (
        <div className="cp-film__pull">
          <header><PullRequestIcon /><p><b>{words.request}</b><span>{words.pull}</span></p><ins>+<Climb to={GO.lines} at={GO.shipped} over={0.8} /></ins></header>
          <footer>{words.checks.map((check, at) => now >= GO.checks[at] && <span key={check}><CheckIcon />{check}</span>)}</footer>
        </div>
      )}
    </>
  );
}

const clock = (minutes: number) => { const at = (22 * 60 + minutes) % (24 * 60); return `${String(Math.floor(at / 60)).padStart(2, '0')}:${String(at % 60).padStart(2, '0')}`; };

function Night({ now }: { now: number }) {
  const words = t.tour.scene;
  const { at, over, count, minutes, alone } = DELIVERED;
  return (
    <>
      {now >= at && <div className="cp-film__count"><span>{now >= alone ? <WakeIcon /> : <RestIcon />}<Climb to={minutes} at={at} over={over} written={clock} /></span><b><Climb to={count} at={at} over={over} /></b>{words.delivered}</div>}
      {words.night.map((name, row): ReactNode => now >= nightComes(row) && <div key={name} className="cp-film__night" data-row={row} data-left={now >= alone || undefined}><b>{name}</b><LiveFlow size="mini" label={name} plan={nightPlan(row, now, (role) => words.roles[role].name)} /></div>)}
    </>
  );
}

