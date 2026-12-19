import { Fragment } from 'react';
import { t } from '../i18n/index.ts';
import { MODIFIER } from '../lib/platform.ts';
import { AgentMark, type MarkSize, PersonMark } from './AgentMark.tsx';
import { AlertIcon, CheckIcon, ClockIcon, GlobeIcon, LockIcon, MergeIcon, ModsIcon, PauseIcon, PinIcon, PopOutIcon, SendIcon, SparklesIcon, WebhookIcon } from './Icons.tsx';

/** The drawings of the tour and of the news: one per feature, made of the room's own characters and of Open Space's windows. */
export type Art = 'room' | 'parallel' | 'automata' | 'mods' | 'browser' | 'layout' | 'pipeline' | 'halt' | 'accounts' | 'verdict' | 'waits' | 'cards';

const STRANGERS = ['Designer', 'Développeur', 'Testeur QA'] as const;
const SELF = '';

function Mark({ who, size = 'sm' }: { who: string; size?: MarkSize }) {
  return who ? <AgentMark name={who} size={size} /> : <PersonMark name="self" size={size} />;
}

function Figure({ look }: { look: string }) {
  return <span className="cp-art__figure"><Mark who={look} size="xl" /></span>;
}

/** A state's sign, as on the labels above the people in the room. */
function Sign({ state }: { state: 'working' | 'waiting' | 'done' }) {
  return <span className="cp-art__sign" data-state={state} aria-hidden="true">{state === 'working' ? '…' : state === 'waiting' ? '!' : <CheckIcon />}</span>;
}

function Room({ look }: { look: string }) {
  const cast = t.showcase.tour.cast;
  const people = [
    { state: 'working', look: STRANGERS[0], posture: 'sit', gesture: 'typing' },
    { state: 'waiting', look, posture: 'stand', gesture: 'raising' },
    { state: 'done', look: STRANGERS[1], posture: 'stand', gesture: 'none' },
  ] as const;
  return (
    <div className="cp-art__room">
      {people.map((person) => (
        <figure key={person.state} className="cp-art__person" data-state={person.state}>
          <figcaption className="cp-art__label"><Sign state={person.state} />{cast[person.state]}</figcaption>
          <div className="cp-art__body">
            <Figure look={person.look} />
            {person.posture === 'sit' && <span className="cp-art__desk" aria-hidden="true"><span /></span>}
          </div>
        </figure>
      ))}
    </div>
  );
}

const LINES = ['first', 'second', 'third'];

function Lines({ count = 3 }: { count?: number }) {
  return <span className="cp-art__lines">{LINES.slice(0, count).map((line) => <span key={line} />)}</span>;
}

function Parallel({ look }: { look: string }) {
  const words = t.showcase.tour.art;
  const people = [{ layer: 0, look: STRANGERS[2] }, { layer: 1, look: STRANGERS[0] }, { layer: 2, look }];
  return (
    <div className="cp-art__parallel">
      <div className="cp-art__stack">
        {people.map(({ layer, look: person }) => (
          <div key={layer} className="cp-art__window" data-layer={layer}>
            <div className="cp-art__bar"><Mark who={person} size="xs" /><Lines count={1} /></div>
            <Lines count={layer === 2 ? 3 : 2} />
            {layer === 2 && <span className="cp-art__typing" aria-hidden="true"><span /><span /><span /></span>}
          </div>
        ))}
      </div>
      <div className="cp-art__keys">
        <span><kbd className="cp-kbd">N</kbd>{words.newSession}</span>
        <span><kbd className="cp-kbd">{MODIFIER}</kbd><kbd className="cp-kbd">K</kbd>{words.search}</span>
      </div>
    </div>
  );
}

function Automata() {
  const words = t.showcase.tour.art;
  return (
    <div className="cp-art__automata">
      <div className="cp-art__triggers">
        <span className="cp-art__chip"><ClockIcon />{words.schedule}</span>
        <span className="cp-art__chip"><WebhookIcon />{words.webhook}</span>
      </div>
      <div className="cp-art__robot"><Mark who="Automate" size="xl" /></div>
      <div className="cp-art__chat">
        <p className="cp-art__bubble" data-from="bot"><SendIcon />{words.telegram}</p>
        <p className="cp-art__bubble" data-from="me">{words.telegramReply}</p>
      </div>
    </div>
  );
}

function Mods() {
  const words = t.showcase.tour.art;
  return (
    <div className="cp-art__mods">
      <p className="cp-art__prompt"><SparklesIcon /><span className="cp-art__typed">{words.modPrompt}</span></p>
      <div className="cp-art__window" data-mod="true">
        <div className="cp-art__bar"><ModsIcon /><span>{words.modTitle}</span><span className="cp-art__dots" aria-hidden="true"><span /><span /></span></div>
        <p className="cp-art__timer">24:13</p>
        <span className="cp-art__progress" aria-hidden="true"><span /></span>
      </div>
    </div>
  );
}

function Browser({ look }: { look: string }) {
  const words = t.showcase.tour.art;
  return (
    <div className="cp-art__browser">
      <div className="cp-art__window" data-pip="true">
        <div className="cp-art__bar"><Mark who={look} size="xs" /><span>{words.tester}</span><GlobeIcon /></div>
        <p className="cp-art__address">{words.address}</p>
        <div className="cp-art__page">
          <Lines count={1} />
          <span className="cp-art__field" />
          <span className="cp-art__field" />
          <span className="cp-art__cta">{words.signUp}</span>
          <svg className="cp-art__cursor" viewBox="0 0 16 20" aria-hidden="true"><path d="M1 1 L1 16 L5 12 L8 19 L11 18 L8 11 L14 11 Z" /></svg>
        </div>
      </div>
    </div>
  );
}

function Layout({ look }: { look: string }) {
  const words = t.showcase.tour.art;
  return (
    <div className="cp-art__layout">
      <div className="cp-art__screen">
        <div className="cp-art__mini-room">
          {[STRANGERS[0], look, STRANGERS[1]].map((person, index) => <Mark key={LINES[index]} who={person} size="md" />)}
        </div>
        <div className="cp-art__window" data-out="true">
          <div className="cp-art__bar"><PopOutIcon /><Lines count={1} /><PinIcon /></div>
          <Lines count={2} />
        </div>
        <span className="cp-art__chip" data-floating="true"><PinIcon />{words.popOut}</span>
      </div>
      <div className="cp-art__keys">
        <span><kbd className="cp-kbd">tab</kbd>{words.hide}</span>
        <span><kbd className="cp-kbd">{MODIFIER}</kbd><kbd className="cp-kbd">.</kbd>{words.focus}</span>
      </div>
    </div>
  );
}

function Pipeline({ look }: { look: string }) {
  const words = t.showcase.tour.art;
  const steps = [
    { name: words.pipelineSpec, look: STRANGERS[1], state: 'done' },
    { name: words.pipelineDev, look: STRANGERS[0], state: 'working' },
    { name: words.pipelineTest, look: STRANGERS[2], state: 'locked' },
  ] as const;
  return (
    <div className="cp-art__pipeline">
      <div className="cp-art__node" data-lead="true">
        <Mark who={look} size="md" />
        <span><b>{words.pipelineLead}</b><small>{words.pipelineConductor}</small></span>
      </div>
      <span className="cp-art__drop" />
      <div className="cp-art__flow">
        {steps.map((step, index) => (
          <Fragment key={step.name}>
            {index > 0 && <span className="cp-art__link" data-state={step.state} />}
            <div className="cp-art__node" data-state={step.state}>
              <Mark who={step.look} size="sm" />
              <b>{step.name}</b>
              {step.state === 'locked' ? <span className="cp-art__lock"><LockIcon /></span> : <Sign state={step.state} />}
            </div>
          </Fragment>
        ))}
      </div>
    </div>
  );
}

function Halt({ look }: { look: string }) {
  const words = t.showcase.tour.art;
  return (
    <div className="cp-art__halt">
      <Figure look={look} />
      <div className="cp-art__run">
        <div className="cp-art__node" data-state="done">
          <Mark who={STRANGERS[1]} size="sm" />
          <b>{words.pipelineSpec}</b>
          <Sign state="done" />
        </div>
        <div className="cp-art__node" data-state="blocked">
          <Mark who={STRANGERS[0]} size="sm" />
          <span><b>{words.pipelineDev}</b><small>{words.haltReason}</small></span>
          <span className="cp-art__sign" data-state="blocked"><AlertIcon /></span>
        </div>
        <div className="cp-art__node" data-state="locked">
          <Mark who={STRANGERS[2]} size="sm" />
          <b>{words.pipelineTest}</b>
          <span className="cp-art__lock"><LockIcon /></span>
        </div>
        <span className="cp-art__stop"><PauseIcon />{words.haltStop}</span>
      </div>
    </div>
  );
}

function Accounts({ look }: { look: string }) {
  const words = t.showcase.tour.art;
  const agents = [
    { name: words.pipelineSpec, look: STRANGERS[1], provider: 'claude', mark: words.accountsMark, note: words.accountsClaude },
    { name: words.pipelineDev, look: STRANGERS[0], provider: 'deepseek', mark: 'D', note: words.accountsSpent },
    { name: words.pipelineTest, look: STRANGERS[2], provider: 'codex', mark: 'C', note: words.accountsCodex },
  ] as const;
  return (
    <div className="cp-art__halt">
      <Figure look={look} />
      <div className="cp-art__run">
        {agents.map((agent) => (
          <div key={agent.name} className="cp-art__node">
            <Mark who={agent.look} size="sm" />
            <span><b>{agent.name}</b><small>{agent.note}</small></span>
            <span className="cp-art__account" data-provider={agent.provider}>{agent.mark}</span>
          </div>
        ))}
      </div>
    </div>
  );
}

function Verdict({ look }: { look: string }) {
  const words = t.showcase.tour.art;
  return (
    <div className="cp-art__verdict">
      <div className="cp-art__window" data-flow="true">
        <div className="cp-art__tabs">
          <span>{words.verdictChat}</span>
          <span data-active="true">{words.verdictFlow}</span>
        </div>
        <div className="cp-art__column">
          <div className="cp-art__node">
            <Mark who={STRANGERS[1]} size="sm" />
            <b>{words.pipelineSpec}</b>
            <span className="cp-art__verdict-mark" data-verdict="ok">OK</span>
          </div>
          <span className="cp-art__step" data-verdict="ok" />
          <div className="cp-art__node" data-verdict="ko">
            <Mark who={look} size="sm" />
            <span><b>{words.pipelineDev}</b><small>{words.verdictReason}</small></span>
            <span className="cp-art__verdict-mark" data-verdict="ko">KO</span>
          </div>
          <span className="cp-art__step" />
          <div className="cp-art__node" data-state="locked">
            <Mark who={STRANGERS[2]} size="sm" />
            <span><b>{words.pipelineTest}</b><small>{words.verdictHeld}</small></span>
            <span className="cp-art__lock"><LockIcon /></span>
          </div>
        </div>
      </div>
    </div>
  );
}

function Waits({ look }: { look: string }) {
  const words = t.showcase.tour.art;
  return (
    <div className="cp-art__verdict">
      <div className="cp-art__window" data-flow="true">
        <div className="cp-art__column">
          <div className="cp-art__node">
            <Mark who={STRANGERS[1]} size="sm" />
            <b>{words.waitsPull}</b>
            <span className="cp-art__verdict-mark" data-verdict="ok">OK</span>
          </div>
          <span className="cp-art__step" data-verdict="ok" />
          <span className="cp-art__gate" data-kind="pullRequest"><MergeIcon />{words.waitsMerged}</span>
          <span className="cp-art__step" data-verdict="ok" />
          <div className="cp-art__node" data-state="working">
            <Mark who={look} size="sm" />
            <b>{words.waitsDeploy}</b>
            <Sign state="working" />
          </div>
          <span className="cp-art__step" />
          <span className="cp-art__gate" data-kind="delay"><ClockIcon />{words.waitsDelay}</span>
          <span className="cp-art__step" />
          <div className="cp-art__node" data-state="locked">
            <Mark who={STRANGERS[2]} size="sm" />
            <b>{words.waitsHealth}</b>
            <span className="cp-art__lock"><LockIcon /></span>
          </div>
        </div>
      </div>
    </div>
  );
}

function Cards({ look }: { look: string }) {
  const people = [{ id: 'me', look }, { id: 'first', look: STRANGERS[0] }, { id: 'second', look: STRANGERS[1] }];
  return (
    <div className="cp-art__cards">
      <div className="cp-art__card" data-part="rail"><span /><span data-on="true" /><span /><span /></div>
      <div className="cp-art__card" data-part="list">
        {people.map((person) => (
          <div key={person.id} className="cp-art__card-row" data-on={person.id === 'me' || undefined}>
            <Mark who={person.look} size="xs" />
            <Lines count={2} />
          </div>
        ))}
      </div>
      <div className="cp-art__card" data-part="session">
        <div className="cp-art__card-head"><Mark who={look} size="xs" /><Lines count={1} /></div>
        <Lines count={3} />
        <span className="cp-art__card-field"><Lines count={1} /><i /></span>
      </div>
      <div className="cp-art__card" data-part="panel"><Lines count={3} /><Lines count={2} /></div>
    </div>
  );
}

export function ShowcaseArt({ art }: { art: Art }) {
  const self = SELF;
  return (
    <div className="cp-art" data-art={art} aria-hidden="true">
      {art === 'room' && <Room look={self} />}
      {art === 'parallel' && <Parallel look={self} />}
      {art === 'automata' && <Automata />}
      {art === 'mods' && <Mods />}
      {art === 'browser' && <Browser look={self} />}
      {art === 'layout' && <Layout look={self} />}
      {art === 'pipeline' && <Pipeline look={self} />}
      {art === 'halt' && <Halt look={self} />}
      {art === 'accounts' && <Accounts look={self} />}
      {art === 'verdict' && <Verdict look={self} />}
      {art === 'waits' && <Waits look={self} />}
      {art === 'cards' && <Cards look={self} />}
    </div>
  );
}
