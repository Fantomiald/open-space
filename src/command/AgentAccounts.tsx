// The other agents in Settings > Accounts: one row each, beside the Claude accounts, with its usage, the default one,
// the order they take over in at a usage limit, and its sheet (on or off, model, the command of one the user added).
import { useCallback, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { parseCustomCommand } from '../../shared/custom-command.ts';
import { agentChange, agentClis, agentModel, agentOn, IMAGE_AGENTS, type ImageAgentChoice, imageOrder, workerKey, type WorkerCli } from '../../shared/protocol.ts';
import { accountBase, accountKind, type AddedAgent, addedAgent, isBuiltIn, newAccountId, tellsUsage } from '../../shared/providers.ts';
import { workerLimit } from '../state/agent-accounts.ts';
import { t } from '../i18n/index.ts';
import { capitalized, resetLabel } from '../lib/format.ts';
import { useSessions } from '../state/sessions.ts';
import { Meter } from './AccountMeter.tsx';
import { Copyable } from './Copyable.tsx';
import { CheckIcon, ChevronDownIcon, ImageIcon, MoreIcon, OffIcon, RefreshIcon, KeyIcon, PauseIcon, PlusIcon, PowerIcon, SettingsIcon, SparklesIcon, StarIcon, TerminalIcon, TypeIcon, RemoveIcon } from './Icons.tsx';
import { AgentBadge } from './AgentBadge.tsx';
import { commandError, NodeText, RecheckButton } from './AgentCatalog.tsx';
import { lacksNode, withoutAgent } from '../state/agent-catalog.ts';
import { Modal } from './Modal.tsx';
import { Row } from './PrefsRow.tsx';
import { agentRow } from './Accounts.tsx';
import { RelayMoves, RosterRow, RosterUsage } from './Roster.tsx';
import type { RelayPlace } from './useRelayOrder.ts';
import { useNow } from '../lib/useNow.ts';
import { Switch } from './Switch.tsx';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';
import { SureButton } from './Sure.tsx';
import { askSure } from '../state/sure.ts';
import { agentName } from '../state/agent-name.ts';

function useAgentStatus(cli: WorkerCli) {
  const preferences = useSessions((s) => s.preferences);
  const status = useSessions((s) => s.workerStatus[cli]);
  const details = useSessions((s) => s.workerDetails[cli]);
  const needsNode = useSessions((s) => lacksNode(cli, { status: s.workerStatus, needsNode: s.needsNode }));
  const words = t.common.accounts.agents;
  const own = isBuiltIn(cli) ? t.settings.prefs.rows[workerKey(cli)] : words;
  const added = addedAgent(preferences, cli);
  const limit = status === 'ready' ? workerLimit(details) : null;
  const name = agentName(cli, preferences);
  const base = accountBase(cli);
  const missing = (): string => {
    if (base) return words.account.missing(agentName(base, preferences));
    if (needsNode) return words.needsNode(name);
    if (isBuiltIn(cli)) return t.settings.prefs.rows[workerKey(cli)].missing;
    if (added?.command === undefined) return words.onComputer;
    const parsed = parseCustomCommand(added.command);
    return parsed.ok ? words.notFound : commandError(parsed.error);
  };
  const hint = !agentOn(cli, preferences) ? words.off : status === 'ready' ? words.ready(details?.plan && capitalized(details.plan)) : status === 'signedOut' ? (base ? (accountKind(base) === 'key' ? words.account.keyMissing : t.common.accounts.signedOut) : own.signedOut) : missing();
  return { preferences, status, details, limit, hint, name, needsNode };
}

export function AgentRow({ cli, isDefault, place }: { cli: WorkerCli; isDefault: boolean; place: RelayPlace | null }) {
  const now = useNow(60_000);
  const [open, setOpen] = useState(false);
  const [sheet, setSheet] = useState(false);
  const [adding, setAdding] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu);
  const { preferences, status, details, limit, hint, name, needsNode } = useAgentStatus(cli);
  const added = addedAgent(preferences, cli);
  const words = t.common.accounts;
  const store = useSessions.getState;
  const pick = (action: () => void) => () => { close(); action(); };
  if (!status && !added && !needsNode) return null;
  const usage = agentRow(cli, name, status === 'ready', details, now);
  return (
    <RosterRow
      id={`setting-agent-${cli}`} badge={<AgentBadge cli={cli} missing={!status} />} name={name} place={place} isDefault={isDefault} meta={<NodeText text={hint} />}
      title={<><b>{name}</b>{isDefault && <span className="cp-accounts__tag">{words.isDefault}</span>}{limit && limit.percent >= 90 && <span className="cp-accounts__tag" data-tone="error">{words.nearLimit}</span>}</>}
      usage={<RosterUsage five={usage.five} longer={usage.longer}>{status === 'ready' ? usage.note : undefined}</RosterUsage>}
      menu={(
      <div className="cp-accounts__more" ref={box}>
        <button type="button" className="cp-icon-button" aria-expanded={open} aria-haspopup="menu" aria-label={words.more(name)} title={words.more(name)} onClick={() => (open ? close() : setOpen(true))}><MoreIcon /></button>
        {open && (
          <div className="cp-detail__menu cp-accounts__menu" role="menu" aria-label={words.more(name)} ref={menu} popover="manual">
            {status === 'ready' && !isDefault && <button type="button" role="menuitem" onClick={pick(() => store().setPreferences({ defaultProvider: cli }))}><StarIcon />{words.makeDefault}</button>}
            <button type="button" role="menuitem" onClick={pick(() => setSheet(true))}><SettingsIcon />{words.agents.settings}</button>
            {!accountBase(cli) && status && (accountKind(cli)
              ? <button type="button" role="menuitem" onClick={pick(() => setAdding(true))}><PlusIcon />{words.agents.addAccount}</button>
              : <button type="button" role="menuitem" disabled title={onlyOne(cli, name)}><PlusIcon />{words.agents.addAccount}</button>)}
            <RelayMoves place={place} close={close} />
            {!isBuiltIn(cli) && !accountBase(cli) && <button type="button" role="menuitem" data-variant="danger" onClick={pick(() => askSure({ title: t.common.sure.remove(name), said: t.common.sure.agent, yes: t.common.sure.removeYes, act: () => store().setPreferences(withoutAgent(store().preferences, cli)) }))}><RemoveIcon />{words.agents.removeCustom}</button>}
          </div>
        )}
      </div>
      )}
    >
      {sheet && <AgentSheet cli={cli} isDefault={isDefault} onClose={() => setSheet(false)} />}
      {adding && <AddAccountDialog base={cli} onClose={() => setAdding(false)} />}
    </RosterRow>
  );
}

/** Why an agent has no other account here. */
const onlyOne = (cli: WorkerCli, name: string) => (cli === 'opencode' ? t.common.accounts.agents.account.opencode : t.common.accounts.agents.account.onlyOne(name));

/** Another account of an agent: its name, its key when it has no sign-in of its own, then what signs in to it. */
function AddAccountDialog({ base, onClose }: { base: WorkerCli; onClose: () => void }) {
  const preferences = useSessions((s) => s.preferences);
  const [added, setAdded] = useState<WorkerCli | null>(null);
  const [name, setName] = useState('');
  const [key, setKey] = useState('');
  const line = useSessions((s) => (added ? s.workerDetails[added]?.signIn : undefined));
  const status = useSessions((s) => (added ? s.workerStatus[added] : undefined));
  const words = t.common.accounts.agents;
  const agent = agentName(base, preferences);
  const keyed = accountKind(base) === 'key';
  const add = () => {
    const { setPreferences, send } = useSessions.getState();
    const id = newAccountId(base, preferences.agents ?? []);
    setPreferences({ agents: [...(preferences.agents ?? []), { id, name: name.trim() || `${agent} ${id.split('--')[1]}`, on: true, model: '' }] });
    if (keyed) { send({ t: 'agentAccountKey', cli: id, key: key.trim() }); onClose(); return; }
    setAdded(id);
  };
  return createPortal(
    <Modal title={words.account.title(agent)} onClose={onClose}>
      {added ? (
        <div className="cp-agent-sheet">
          <p className="cp-muted cp-accounts__note">{status === 'ready' ? words.readyText : words.account.run}</p>
          {line && status !== 'ready' && <Copyable text={line} />}
          <div className="cp-form__actions">
            {status !== 'ready' && <RecheckButton variant="primary" />}
            <button type="button" className="cp-button" data-variant={status === 'ready' ? 'primary' : undefined} onClick={onClose}>{words.done}</button>
          </div>
        </div>
      ) : (
        <form className="cp-form cp-accounts__form" onSubmit={(event) => { event.preventDefault(); if (!keyed || key.trim()) add(); }}>
          <p className="cp-muted cp-accounts__note">{!keyed ? words.account.signIn(agent) : base === 'gemini' ? words.account.gemini : words.account.copilot}</p>
          <label>
            {words.account.name}
            <input value={name} maxLength={30} placeholder={`${agent} 2`} spellCheck={false} data-autofocus onChange={(event) => setName(event.target.value)} />
          </label>
          {keyed && (
            <label>
              {words.account.key}
              <input type="password" value={key} autoComplete="off" onChange={(event) => setKey(event.target.value)} />
              <small className="cp-muted">{words.account.keyHint}</small>
            </label>
          )}
          <div className="cp-form__actions">
            <button type="button" className="cp-button" data-variant="quiet" onClick={onClose}>{t.common.accounts.cancel}</button>
            <button type="submit" className="cp-button" data-variant="primary" disabled={keyed && !key.trim()}>{words.add}</button>
          </div>
        </form>
      )}
    </Modal>,
    document.body,
  );
}

/** Its own name and key, and what signs in to it. */
function AccountFields({ agent, base, ready, signIn }: { agent: AddedAgent; base: WorkerCli; ready: boolean; signIn?: string }) {
  const words = t.common.accounts.agents;
  const rename = (name: string) => {
    const { preferences, setPreferences } = useSessions.getState();
    setPreferences({ agents: (preferences.agents ?? []).map((each) => (each.id === agent.id ? { ...each, name } : each)) });
  };
  return (
    <>
      <Row id="agentName" icon={<TypeIcon />} title={words.name} hint={words.nameHint}>
        <SavedInput label="setting-agentName-title" value={agent.name} placeholder={words.namePlaceholder} maxLength={30} onSave={rename} />
      </Row>
      {accountKind(base) === 'key'
        ? (
          <Row id="agentKey" icon={<KeyIcon />} title={words.account.key} hint={words.account.keyHint}>
            <SavedInput label="setting-agentKey-title" value="" secret placeholder={ready ? words.account.keyKept : ''} maxLength={500} onSave={(key) => { if (key.trim()) useSessions.getState().send({ t: 'agentAccountKey', cli: agent.id, key: key.trim() }); }} />
          </Row>
        )
        : !ready && signIn && <Row id="agentSignIn" wide icon={<TerminalIcon />} title={words.signIn} hint={words.account.run}><Copyable text={signIn} /></Row>}
    </>
  );
}

/** An agent's sheet: its usage, its switch (off, Snowkite never uses it), its model, and an added agent's name and command. */
function AgentSheet({ cli, isDefault, onClose }: { cli: WorkerCli; isDefault: boolean; onClose: () => void }) {
  const { preferences, status, details, hint, name, needsNode } = useAgentStatus(cli);
  const words = t.common.accounts.agents;
  const rows = t.settings.prefs.rows;
  const store = useSessions.getState;
  const added = addedAgent(preferences, cli);
  const base = accountBase(cli);
  const chosen = agentModel(cli, preferences);
  const models = details?.models ?? [];
  const limits = status === 'ready' ? details?.limits ?? [] : [];
  const setModel = (model: string) => store().setPreferences(agentChange(cli, preferences, { model }));
  return createPortal(
    <Modal title={name} onClose={onClose}>
      <div className="cp-agent-sheet">
        <p className="cp-muted"><NodeText text={hint} /></p>
        {limits.length > 0 && (
          <div className="cp-agent-sheet__usage">
            {limits.map((limit) => <Meter key={limit.windowMinutes} label={`${rows.codexWorker.window(limit.windowMinutes)} · ${resetLabel(limit.resetsAt, new Date())}`} value={Math.round(limit.resetsAt <= Date.now() ? 0 : limit.percent)} />)}
          </div>
        )}
        {status === 'ready' && limits.length === 0 && <p className="cp-muted cp-accounts__note">{tellsUsage(cli) ? t.common.accounts.noUsage : words.noUsage(name)}</p>}
        <div className="cp-prefs__card">
          {added && base && <AccountFields agent={added} base={base} ready={status === 'ready'} signIn={details?.signIn} />}
          {added?.command !== undefined && <CommandFields agent={added} command={added.command} />}
          <Row id="sheet-on" icon={<PowerIcon />} title={words.use(name)} hint={words.useHint}>
            <Switch checked={agentOn(cli, preferences)} label={words.use(name)} onChange={(on) => store().setPreferences(agentChange(cli, preferences, { on }))} />
          </Row>
          <Row id="sheet-model" icon={<SparklesIcon />} title={words.model} hint={words.modelHint}>
            {models.length ? (
              <select aria-labelledby="setting-sheet-model-title" value={chosen} onChange={(event) => setModel(event.target.value)}>
                <option value="">{words.modelPlaceholder}</option>
                {models.map((model) => <option key={model.id} value={model.id}>{model.name}</option>)}
                {chosen && !models.some((model) => model.id === chosen) && <option value={chosen}>{chosen}</option>}
              </select>
            ) : <SavedInput label="setting-sheet-model-title" value={chosen} placeholder={words.modelPlaceholder} maxLength={100} onSave={setModel} />}
          </Row>
        </div>
        {!base && <p className="cp-muted">{words.claudeOnly}</p>}
        <div className="cp-form__actions">
          {added?.command !== undefined && <SureButton label={words.removeCustom} ask={{ title: t.common.sure.remove(name), said: t.common.sure.agent, yes: t.common.sure.removeYes, act: () => { store().setPreferences(withoutAgent(preferences, cli)); onClose(); } }} />}
          {base && <SureButton label={words.account.remove} ask={{ title: t.common.sure.remove(name), said: t.common.sure.account, yes: t.common.sure.removeYes, act: () => { if (store().send({ t: 'removeAgentAccount', cli })) onClose(); } }} />}
          {status === 'ready' && !isDefault && <button type="button" className="cp-button" onClick={() => store().setPreferences({ defaultProvider: cli })}><StarIcon />{t.common.accounts.makeDefault}</button>}
          {(needsNode || (base && status !== 'ready')) && <RecheckButton />}
          <button type="button" className="cp-button" data-variant="primary" data-autofocus onClick={onClose}>{words.done}</button>
        </div>
      </div>
    </Modal>,
    document.body,
  );
}

/** A text field saved when it loses focus or Enter is pressed, not at each key. */
function SavedInput({ label, value, placeholder, maxLength, mono, secret, onSave }: { label: string; value: string; placeholder: string; maxLength: number; mono?: boolean; secret?: boolean; onSave: (value: string) => void }) {
  const [text, setText] = useState(value);
  const save = () => { if (text !== value) onSave(text); };
  return (
    <input
      type={secret ? 'password' : 'text'} aria-labelledby={label} className={mono ? 'cp-agent-sheet__command' : undefined} value={text} placeholder={placeholder} maxLength={maxLength} spellCheck={false} autoCapitalize="off" autoCorrect="off"
      onChange={(event) => setText(event.target.value)} onBlur={save} onKeyDown={(event) => { if (event.key === 'Enter') save(); }}
    />
  );
}

function CommandFields({ agent, command }: { agent: AddedAgent; command: string }) {
  const words = t.common.accounts.agents;
  const save = (change: { name?: string; command?: string }) => {
    const { preferences, setPreferences } = useSessions.getState();
    setPreferences({ agents: (preferences.agents ?? []).map((each) => (each.id === agent.id ? { ...each, ...change } : each)) });
  };
  return (
    <>
      <Row id="agentName" icon={<TypeIcon />} title={words.name} hint={words.nameHint}>
        <SavedInput label="setting-agentName-title" value={agent.name} placeholder={words.namePlaceholder} maxLength={30} onSave={(name) => save({ name })} />
      </Row>
      <Row id="agentCommand" wide icon={<TerminalIcon />} title={words.command} hint={words.commandHint}>
        <SavedInput label="setting-agentCommand-title" mono value={command} placeholder={words.commandPlaceholder} maxLength={1000} onSave={(line) => { if (line.trim()) save({ command: line }); }} />
      </Row>
    </>
  );
}

/** What the sessions a usage limit stops do: ask, or go on with the first agent of the list. */
export function AgentLimitRow() {
  const status = useSessions((s) => s.workerStatus);
  const preferences = useSessions((s) => s.preferences);
  const words = t.common.accounts.agents;
  if (!agentClis(preferences).some((cli) => status[cli] === 'ready')) return null;
  return (
    <Row id="providerFallback" icon={<PauseIcon />} title={words.atLimit} hint={words.atLimitHint}>
      <Switch checked={preferences.providerFallback} label={words.atLimit} onChange={(providerFallback) => useSessions.getState().setPreferences({ providerFallback })} />
    </Row>
  );
}

/** Why an agent that draws cannot be picked for images, or null when it can. */
function imageBlock(status: string | undefined, on: boolean, needsNode: boolean): string | null {
  const words = t.common.accounts.agents.images;
  if (needsNode) return t.onboarding.check.needsNode;
  if (!status) return words.notFound;
  if (!on) return words.off;
  return null;
}

/** Which agent draws the pictures Claude is asked for, and whether another takes over. */
export function ImageAgentRows() {
  const preferences = useSessions((s) => s.preferences);
  const workerStatus = useSessions((s) => s.workerStatus);
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu);
  const words = t.common.accounts.agents.images;
  const needsNode = useSessions((s) => s.needsNode);
  const blockOf = (cli: (typeof IMAGE_AGENTS)[number]) => imageBlock(workerStatus[cli], preferences[workerKey(cli)], lacksNode(cli, { status: workerStatus, needsNode }));
  const usable = IMAGE_AGENTS.filter((cli) => !blockOf(cli));
  const automatic = imageOrder({ ...preferences, imageAgent: 'auto' }, usable).map((cli) => agentName(cli, preferences));
  const wanted = preferences.imageAgent;
  const chosen: ImageAgentChoice = wanted === 'off' || (wanted !== 'auto' && usable.includes(wanted)) ? wanted : 'auto';
  const chosenName = chosen === 'off' ? words.none : chosen === 'auto' ? words.auto : agentName(chosen, preferences);
  const store = useSessions.getState;
  const pick = (value: ImageAgentChoice) => { store().setPreferences({ imageAgent: value }); setOpen(false); };
  const others = agentClis(preferences).filter((cli) => !IMAGE_AGENTS.some((each) => each === cli) && workerStatus[cli]).map((cli) => agentName(cli, preferences));
  return (
    <>
        <Row id="imageAgent" icon={<ImageIcon />} title={words.who} hint={words.whoHint}>
          <div className="cp-account" data-field ref={box}>
            <button type="button" className="cp-account__trigger" aria-expanded={open} aria-haspopup="menu" aria-label={`${words.who}: ${chosenName}`} onClick={() => setOpen(!open)}>
              {chosen === 'auto' || chosen === 'off' ? <span className="cp-account__badge" data-inherit aria-hidden="true">{chosen === 'off' ? <OffIcon /> : <ImageIcon />}</span> : <AgentBadge cli={chosen} missing={false} />}
              <span className="cp-account__name">{chosenName}</span>
              <ChevronDownIcon />
            </button>
            {open && (
              <div className="cp-account__menu" role="menu" aria-label={words.who} ref={menu} popover="manual">
                <p className="cp-account__heading">{words.who}</p>
                <button type="button" role="menuitemradio" aria-checked={chosen === 'off'} className="cp-account__item" onClick={() => pick('off')}>
                  <span className="cp-account__badge" data-inherit aria-hidden="true"><OffIcon /></span>
                  <span className="cp-account__text"><span className="cp-account__title">{words.none}</span><span className="cp-account__meta">{words.noneHint}</span></span>
                  {chosen === 'off' && <CheckIcon />}
                </button>
                <button type="button" role="menuitemradio" aria-checked={chosen === 'auto'} className="cp-account__item" onClick={() => pick('auto')}>
                  <span className="cp-account__badge" data-inherit aria-hidden="true"><ImageIcon /></span>
                  <span className="cp-account__text"><span className="cp-account__title">{words.auto}</span><span className="cp-account__meta">{automatic.length ? words.autoOrder(automatic) : words.noneReady}</span></span>
                  {chosen === 'auto' && <CheckIcon />}
                </button>
                <div className="cp-account__separator" />
                {IMAGE_AGENTS.map((cli) => {
                  const blocked = blockOf(cli);
                  return (
                    <button key={cli} type="button" role="menuitemradio" aria-checked={chosen === cli} className="cp-account__item" disabled={!!blocked} onClick={() => pick(cli)}>
                      <AgentBadge cli={cli} missing={!workerStatus[cli]} />
                      <span className="cp-account__text"><span className="cp-account__title">{agentName(cli, preferences)}</span><span className="cp-account__meta">{blocked ?? (workerStatus[cli] === 'signedOut' ? words.signedOut : words.tool[cli as 'codex' | 'gemini' | 'opencode'])}</span></span>
                      {chosen === cli && <CheckIcon />}
                    </button>
                  );
                })}
                {others.length > 0 && (
                  <>
                    <div className="cp-account__separator" />
                    <p className="cp-account__heading">{words.others(others)}</p>
                  </>
                )}
              </div>
            )}
          </div>
        </Row>
        {chosen !== 'auto' && chosen !== 'off' && (
          <Row id="imageRelay" icon={<RefreshIcon />} title={words.relay} hint={words.relayHint}>
            <Switch checked={preferences.imageRelay} label={words.relay} onChange={(checked) => store().setPreferences({ imageRelay: checked })} />
          </Row>
        )}
    </>
  );
}
