// The agents to add (Settings > Accounts, the onboarding): a grid of the built-in ones and of the ACP catalog, then one
// agent's page, with what installs it or the button that adds it, and the form for a command of the user's own.
import { Fragment, useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { type CustomCommandError, parseCustomCommand } from '../../shared/custom-command.ts';
import type { WorkerSignIn } from '../../shared/protocol.ts';
import { isBuiltIn, type WorkerCli } from '../../shared/providers.ts';
import { t } from '../i18n/index.ts';
import { IS_WINDOWS } from '../lib/platform.ts';
import { agentDefault } from '../state/agent-accounts.ts';
import { agentOffers, catalogAgent, fewOffers, lacksNode, type OfferState, offerState, ownAgentId, withAgent } from '../state/agent-catalog.ts';
import { agentName } from '../state/agent-name.ts';
import { useSessions } from '../state/sessions.ts';
import { signInLine, installCommand } from '../state/setup-agents.ts';
import { AgentBadge } from './AgentBadge.tsx';
import { Copyable } from './Copyable.tsx';
import { CheckIcon, ExternalLinkIcon, RefreshIcon, StartingIcon, SearchIcon, TerminalIcon } from './Icons.tsx';
import { Modal } from './Modal.tsx';

const NODE_SITE = 'nodejs.org';

/** A sentence that may send to Node's site: its address in it is a link. */
export function NodeText({ text }: { text: string }) {
  return text.split(NODE_SITE).map((part, index) => <Fragment key={part}>{index > 0 && <a className="cp-node-link" href={`https://${NODE_SITE}`} target="_blank" rel="noreferrer">{NODE_SITE}</a>}{part}</Fragment>);
}

function useKnown() {
  const preferences = useSessions((s) => s.preferences);
  const status = useSessions((s) => s.workerStatus);
  const catalogFound = useSessions((s) => s.catalogFound);
  const needsNode = useSessions((s) => s.needsNode);
  return { preferences, status, catalogFound, needsNode };
}

export function AgentGrid({ query, onPick, onOwn }: { query: string; onPick: (cli: WorkerCli) => void; onOwn: () => void }) {
  const known = useKnown();
  const [all, setAll] = useState(false);
  const words = t.common.accounts.agents;
  const offers = agentOffers(known, query);
  const whole = all || !!query.trim();
  return (
    <div className="cp-agent-grid">
      {(whole ? offers : fewOffers(known)).map(({ cli, name, state }) => (
        <button key={cli} type="button" className="cp-agent-tile" data-state={state} onClick={() => onPick(cli)}>
          <AgentBadge cli={cli} missing={false} />
          <span className="cp-agent-tile__name">{name}</span>
          {state === 'added' ? <span className="cp-agent-tile__state" title={words.inList}><CheckIcon /></span> : state === 'here' && <span className="cp-accounts__tag">{words.here}</span>}
        </button>
      ))}
      <div className="cp-agent-grid__more">
        {!whole && <button type="button" className="cp-button" data-variant="quiet" onClick={() => setAll(true)}>{words.seeAll(offers.length)}</button>}
        <button type="button" className="cp-button" data-variant="quiet" onClick={onOwn}><TerminalIcon />{words.own}</button>
      </div>
    </div>
  );
}

function offerText(state: OfferState, status: WorkerSignIn | undefined): string {
  const words = t.common.accounts.agents;
  if (state === 'missing') return words.missingText;
  if (state === 'here') return words.hereText;
  if (status === 'ready') return words.readyText;
  return status === 'signedOut' ? words.signedOut : words.notFound;
}

/** One agent of the grid: how to install it, the button that adds it, or how it stands once it is in the list. */
export function AgentOfferPage({ cli, onBack, onDone }: { cli: WorkerCli; onBack: () => void; onDone: () => void }) {
  const known = useKnown();
  const words = t.common.accounts.agents;
  const entry = catalogAgent(cli);
  const name = entry?.name ?? agentName(cli, known.preferences);
  const state = offerState(cli, known);
  const status = known.status[cli];
  const install = installCommand(cli, IS_WINDOWS);
  const signIn = signInLine(cli);
  const store = useSessions.getState;
  const add = () => { if (entry && !isBuiltIn(cli)) store().setPreferences(withAgent(known.preferences, { id: cli, name: entry.name, command: entry.command })); };
  const needsNode = lacksNode(cli, known);
  const text = needsNode ? words.needsNode(name) : offerText(state, status);
  return (
    <div className="cp-agent-sheet">
      <div className="cp-agent-offer">
        <AgentBadge cli={cli} missing={false} />
        <div>
          <strong>{name}</strong>
          <span className="cp-muted"><NodeText text={text} /></span>
        </div>
        {entry && <a className="cp-agent-offer__site" href={entry.site} target="_blank" rel="noreferrer">{words.site}<ExternalLinkIcon /></a>}
      </div>
      {state === 'missing' && !needsNode && (install
        ? <div className="cp-agent-step"><span>{words.install}</span><Copyable text={install} /></div>
        : entry && <p className="cp-muted">{words.installOnSite(name)}</p>)}
      {state === 'here' && entry && <div className="cp-agent-step"><span>{words.runs}</span><Copyable text={entry.command} /></div>}
      {(state === 'missing' && install && signIn || status === 'signedOut') && (signIn
        ? <div className="cp-agent-step"><span>{words.signIn}</span><Copyable text={signIn} /></div>
        : <p className="cp-muted">{words.signInOwn(name)}</p>)}
      <div className="cp-form__actions">
        <button type="button" className="cp-button" data-variant="quiet" onClick={onBack}>{t.common.accounts.back}</button>
        {state === 'missing' || status !== 'ready' && state === 'added' ? <RecheckButton variant="primary" />
          : state === 'here' ? <button type="button" className="cp-button" data-variant="primary" onClick={add}>{words.addNamed(name)}</button>
          : (
            <>
              {agentDefault(known.preferences, known.status) !== cli && <button type="button" className="cp-button" onClick={() => store().setPreferences({ defaultProvider: cli })}>{t.common.accounts.makeDefault}</button>}
              <button type="button" className="cp-button" data-variant="primary" onClick={onDone}>{words.done}</button>
            </>
          )}
      </div>
    </div>
  );
}

/** Looks for the agents again, one installed or signed in to since included. */
export function RecheckButton({ size, variant }: { size?: 'small'; variant?: 'primary' }) {
  const status = useSessions((s) => s.workerStatus);
  const [checked, setChecked] = useState<typeof status | null>(null);
  const busy = checked === status;
  useEffect(() => {
    if (!busy) return;
    const timer = window.setTimeout(() => setChecked(null), 15_000);
    return () => clearTimeout(timer);
  }, [busy]);
  const words = t.common.accounts.agents;
  return (
    <button type="button" className="cp-button" data-size={size} data-variant={variant} disabled={busy} onClick={() => { if (useSessions.getState().send({ t: 'checkSetup' })) setChecked(status); }}>
      {busy ? <StartingIcon /> : <RefreshIcon />}{busy ? words.checking : words.recheck}
    </button>
  );
}

export const commandError = (error: CustomCommandError): string => t.common.accounts.agents.invalid[error];

export function OwnAgentForm({ onBack, onDone }: { onBack: () => void; onDone: () => void }) {
  const [name, setName] = useState('');
  const [command, setCommand] = useState('');
  const words = t.common.accounts.agents;
  const parsed = parseCustomCommand(command);
  const error = command.trim() && !parsed.ok ? commandError(parsed.error) : null;
  const add = () => {
    if (!parsed.ok) return;
    const { preferences, setPreferences } = useSessions.getState();
    setPreferences(withAgent(preferences, { id: ownAgentId(preferences), name: name.trim() || parsed.command.program.split(/[\\/]/).at(-1)!, command: command.trim() }));
    onDone();
  };
  return (
    <form className="cp-form cp-accounts__form" onSubmit={(event) => { event.preventDefault(); add(); }}>
      <p className="cp-muted cp-accounts__note">{words.ownText}</p>
      <label>
        {words.name}
        <input value={name} maxLength={30} placeholder={words.namePlaceholder} spellCheck={false} data-autofocus onChange={(event) => setName(event.target.value)} />
      </label>
      <label>
        {words.command}
        <input className="cp-agent-sheet__command" value={command} maxLength={1000} placeholder={words.commandPlaceholder} spellCheck={false} autoCapitalize="off" autoCorrect="off" onChange={(event) => setCommand(event.target.value)} />
      </label>
      <p className="cp-muted cp-accounts__note" role={error ? 'alert' : undefined}>{error ?? words.commandHint}</p>
      <div className="cp-form__actions">
        <button type="button" className="cp-button" data-variant="quiet" onClick={onBack}>{t.common.accounts.back}</button>
        <button type="submit" className="cp-button" data-variant="primary" disabled={!parsed.ok}>{words.add}</button>
      </div>
    </form>
  );
}

/** The other agents alone, in a dialog of their own: the onboarding's, where Claude has its own step. */
export function AgentCatalogDialog({ onClose }: { onClose: () => void }) {
  const [query, setQuery] = useState('');
  const [step, setStep] = useState<WorkerCli | 'own' | null>(null);
  const back = () => setStep(null);
  return createPortal(
    <Modal title={t.common.accounts.agents.others} onClose={onClose}>
      {step === null ? (
        <div className="cp-adder">
          <AgentSearch query={query} onChange={setQuery} />
          <AgentGrid query={query} onPick={setStep} onOwn={() => setStep('own')} />
        </div>
      ) : step === 'own' ? <OwnAgentForm onBack={back} onDone={onClose} /> : <AgentOfferPage cli={step} onBack={back} onDone={onClose} />}
    </Modal>,
    document.body,
  );
}

export function AgentSearch({ query, onChange }: { query: string; onChange: (query: string) => void }) {
  const label = t.common.accounts.agents.search;
  return (
    <label className="cp-adder__search">
      <SearchIcon />
      <input type="search" value={query} placeholder={label} aria-label={label} autoComplete="off" spellCheck={false} data-autofocus onChange={(event) => onChange(event.target.value)} />
    </label>
  );
}
