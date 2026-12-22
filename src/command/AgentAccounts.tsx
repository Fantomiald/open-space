// The other agents in Settings > Accounts: one row each, beside the Claude accounts, with its usage, the default one,
// the order they take over in at a usage limit, and its sheet (on or off, model, the command of one the user added).
import { useCallback, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { parseCustomCommand } from '../../shared/custom-command.ts';
import { agentChange, agentClis, agentModel, agentOn, IMAGE_AGENTS, type ImageAgentChoice, imageOrder, isWorkerCli, workerKey, type WorkerCli } from '../../shared/protocol.ts';
import { type AddedAgent, addedAgent, isBuiltIn, type Provider, providerOrder } from '../../shared/providers.ts';
import { agentDefault, movedAgent, workerLimit } from '../state/agent-accounts.ts';
import { t } from '../i18n/index.ts';
import { capitalized, resetLabel } from '../lib/format.ts';
import { useSessions } from '../state/sessions.ts';
import { Meter } from './AccountMeter.tsx';
import { CheckIcon, ChevronDownIcon, ChevronUpIcon, ImageIcon, MoreIcon, OffIcon, RefreshIcon, PauseIcon, PowerIcon, RemoveIcon, SettingsIcon, SparklesIcon, StarIcon, TerminalIcon, TypeIcon } from './Icons.tsx';
import { AgentBadge, ProviderLogo } from './AgentBadge.tsx';
import { commandError } from './AgentCatalog.tsx';
import { withoutAgent } from '../state/agent-catalog.ts';
import { Modal } from './Modal.tsx';
import { Choice, Row } from './PrefsRow.tsx';
import { Switch } from './Switch.tsx';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';
import { agentName } from '../state/agent-name.ts';

function useAgentStatus(cli: WorkerCli) {
  const preferences = useSessions((s) => s.preferences);
  const status = useSessions((s) => s.workerStatus[cli]);
  const details = useSessions((s) => s.workerDetails[cli]);
  const words = t.common.accounts.agents;
  const own = isBuiltIn(cli) ? t.settings.prefs.rows[workerKey(cli)] : words;
  const added = addedAgent(preferences, cli);
  const limit = status === 'ready' ? workerLimit(details) : null;
  const missing = (): string => {
    if (isBuiltIn(cli)) return t.settings.prefs.rows[workerKey(cli)].missing;
    if (added?.command === undefined) return words.onComputer;
    const parsed = parseCustomCommand(added.command);
    return parsed.ok ? words.notFound : commandError(parsed.error);
  };
  const hint = !agentOn(cli, preferences) ? words.off : status === 'ready' ? words.ready(details?.plan && capitalized(details.plan)) : status === 'signedOut' ? own.signedOut : missing();
  return { preferences, status, details, limit, hint, name: agentName(cli, preferences) };
}

/** The rows of the agents found or added, those ready to work first; one not installed is only in the add dialog. */
export function AgentRows() {
  const status = useSessions((s) => s.workerStatus);
  const preferences = useSessions((s) => s.preferences);
  const chosen = agentDefault(preferences, status);
  const shown = providerOrder(preferences).filter(isWorkerCli).filter((cli) => status[cli] || addedAgent(preferences, cli));
  const rank = (cli: WorkerCli) => (cli === chosen ? 0 : status[cli] === 'ready' ? 1 : status[cli] ? 2 : 3);
  return <>{shown.sort((a, b) => rank(a) - rank(b)).map((cli) => <AgentRow key={cli} cli={cli} isDefault={cli === chosen} />)}</>;
}

function AgentRow({ cli, isDefault }: { cli: WorkerCli; isDefault: boolean }) {
  const [open, setOpen] = useState(false);
  const [sheet, setSheet] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu);
  const { status, limit, hint, name } = useAgentStatus(cli);
  const words = t.common.accounts;
  const rows = t.settings.prefs.rows;
  const store = useSessions.getState;
  const pick = (action: () => void) => () => { close(); action(); };
  return (
    <div className="cp-prefs__row cp-accounts__row" id={`setting-agent-${cli}`} data-default={isDefault || undefined} data-missing={!status || undefined}>
      <AgentBadge cli={cli} missing={!status} />
      <div className="cp-prefs__row-text">
        <span className="cp-prefs__row-title">
          {name}
          {isDefault && <span className="cp-accounts__tag">{words.isDefault}</span>}
          {limit && limit.percent >= 90 && <span className="cp-accounts__tag" data-tone="error">{words.nearLimit}</span>}
        </span>
        <span className="cp-prefs__row-hint">{hint}</span>
      </div>
      <div className="cp-accounts__meters">
        {limit ? (
          <Meter label={`${rows.codexWorker.window(limit.windowMinutes)} · ${resetLabel(limit.resetsAt, new Date())}`} value={Math.round(limit.percent)} />
        ) : cli === 'codex' && status === 'ready' && <span className="cp-accounts__no-usage">{words.noUsage}</span>}
      </div>
      <div className="cp-accounts__more" ref={box}>
        <button type="button" className="cp-icon-button" aria-expanded={open} aria-haspopup="menu" aria-label={words.more(name)} title={words.more(name)} onClick={() => (open ? close() : setOpen(true))}><MoreIcon /></button>
        {open && (
          <div className="cp-detail__menu cp-accounts__menu" role="menu" aria-label={words.more(name)} ref={menu} popover="manual">
            {status === 'ready' && !isDefault && <button type="button" role="menuitem" onClick={pick(() => store().setPreferences({ defaultProvider: cli }))}><StarIcon />{words.makeDefault}</button>}
            <button type="button" role="menuitem" onClick={pick(() => setSheet(true))}><SettingsIcon />{words.agents.settings}</button>
            {!isBuiltIn(cli) && <button type="button" role="menuitem" data-variant="danger" onClick={pick(() => store().setPreferences(withoutAgent(store().preferences, cli)))}><RemoveIcon />{words.agents.removeCustom}</button>}
          </div>
        )}
      </div>
      {sheet && <AgentSheet cli={cli} isDefault={isDefault} onClose={() => setSheet(false)} />}
    </div>
  );
}

/** An agent's sheet: its usage, its switch (off, Atrium never uses it), its model, and an added agent's name and command. */
function AgentSheet({ cli, isDefault, onClose }: { cli: WorkerCli; isDefault: boolean; onClose: () => void }) {
  const { preferences, status, details, hint, name } = useAgentStatus(cli);
  const words = t.common.accounts.agents;
  const rows = t.settings.prefs.rows;
  const store = useSessions.getState;
  const added = addedAgent(preferences, cli);
  const chosen = agentModel(cli, preferences);
  const models = details?.models ?? [];
  const limits = status === 'ready' ? details?.limits ?? [] : [];
  const setModel = (model: string) => store().setPreferences(agentChange(cli, preferences, { model }));
  return createPortal(
    <Modal title={name} onClose={onClose}>
      <div className="cp-agent-sheet">
        <p className="cp-muted">{hint}</p>
        {limits.length > 0 && (
          <div className="cp-agent-sheet__usage">
            {limits.map((limit) => <Meter key={limit.windowMinutes} label={`${rows.codexWorker.window(limit.windowMinutes)} · ${resetLabel(limit.resetsAt, new Date())}`} value={Math.round(limit.resetsAt <= Date.now() ? 0 : limit.percent)} />)}
          </div>
        )}
        <div className="cp-prefs__card">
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
        <p className="cp-muted">{words.claudeOnly}</p>
        <div className="cp-form__actions">
          {added?.command !== undefined && <button type="button" className="cp-button" data-variant="danger" onClick={() => { store().setPreferences(withoutAgent(preferences, cli)); onClose(); }}><RemoveIcon />{words.removeCustom}</button>}
          {status === 'ready' && !isDefault && <button type="button" className="cp-button" onClick={() => store().setPreferences({ defaultProvider: cli })}><StarIcon />{t.common.accounts.makeDefault}</button>}
          <button type="button" className="cp-button" data-variant="primary" data-autofocus onClick={onClose}>{words.done}</button>
        </div>
      </div>
    </Modal>,
    document.body,
  );
}

/** A text field saved when it loses focus or Enter is pressed, not at each key. */
function SavedInput({ label, value, placeholder, maxLength, mono, onSave }: { label: string; value: string; placeholder: string; maxLength: number; mono?: boolean; onSave: (value: string) => void }) {
  const [text, setText] = useState(value);
  const save = () => { if (text !== value) onSave(text); };
  return (
    <input
      aria-labelledby={label} className={mono ? 'cp-agent-sheet__command' : undefined} value={text} placeholder={placeholder} maxLength={maxLength} spellCheck={false} autoCapitalize="off" autoCorrect="off"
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
  const go = preferences.providerFallback;
  const words = t.common.accounts.agents;
  if (!agentClis(preferences).some((cli) => status[cli] === 'ready')) return null;
  return (
    <Row id="providerFallback" icon={<PauseIcon />} title={words.atLimit} hint={words.atLimitHint}>
      <Choice labelledBy="setting-providerFallback-title" value={go ? 'go' : 'ask'} options={[['ask', words.ask], ['go', words.go]]} onChange={(value) => useSessions.getState().setPreferences({ providerFallback: value === 'go' })} />
    </Row>
  );
}

/** Why an agent that draws cannot be picked for images, or null when it can. */
function imageBlock(status: string | undefined, on: boolean): string | null {
  const words = t.common.accounts.agents.images;
  if (!status) return words.notFound;
  if (!on) return words.off;
  return null;
}

/** Settings > Accounts > Images: which agent draws the pictures Claude is asked for, and whether another takes over. */
export function ImageAgentSection() {
  const preferences = useSessions((s) => s.preferences);
  const workerStatus = useSessions((s) => s.workerStatus);
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu);
  const words = t.common.accounts.agents.images;
  const usable = IMAGE_AGENTS.filter((cli) => !imageBlock(workerStatus[cli], preferences[workerKey(cli)]));
  const automatic = imageOrder({ ...preferences, imageAgent: 'auto' }, usable).map((cli) => agentName(cli, preferences));
  const wanted = preferences.imageAgent;
  const chosen: ImageAgentChoice = wanted === 'off' || (wanted !== 'auto' && usable.includes(wanted)) ? wanted : 'auto';
  const chosenName = chosen === 'off' ? words.none : chosen === 'auto' ? words.auto : agentName(chosen, preferences);
  const relayHint = { off: words.relayOff, auto: words.relayAuto, agent: words.relayHint }[chosen === 'off' || chosen === 'auto' ? chosen : 'agent'];
  const store = useSessions.getState;
  const pick = (value: ImageAgentChoice) => { store().setPreferences({ imageAgent: value }); setOpen(false); };
  const others = agentClis(preferences).filter((cli) => !IMAGE_AGENTS.some((each) => each === cli) && workerStatus[cli]).map((cli) => agentName(cli, preferences));
  return (
    <section className="cp-prefs__group" aria-label={words.title}>
      <h4 className="cp-prefs__group-title">{words.title}</h4>
      <div className="cp-prefs__card">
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
                  const blocked = imageBlock(workerStatus[cli], preferences[workerKey(cli)]);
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
        <Row id="imageRelay" icon={<RefreshIcon />} title={words.relay} hint={relayHint}>
          {chosen === 'auto' || chosen === 'off' ? <Switch checked={chosen === 'auto'} label={words.relay} disabled onChange={() => undefined} /> : <Switch checked={preferences.imageRelay} label={words.relay} onChange={(checked) => store().setPreferences({ imageRelay: checked })} />}
        </Row>
      </div>
    </section>
  );
}

/** Who takes over at a usage limit: the default agent, always first, then the others in the order the user sets. */
export function RelayOrder() {
  const preferences = useSessions((s) => s.preferences);
  const status = useSessions((s) => s.workerStatus);
  const accounts = useSessions((s) => s.accounts);
  const claudeFound = useSessions((s) => s.claude?.found !== false);
  const words = t.common.accounts;
  const first: Provider = agentDefault(preferences, status) ?? 'claude';
  const signedIn = accounts.filter((account) => account.loggedIn && !account.api).length;
  const shown = providerOrder(preferences).filter((each) => each !== first && (each === 'claude' ? claudeFound : !!status[each] && agentOn(each, preferences)));
  if (!shown.length || !agentClis(preferences).some((cli) => status[cli] === 'ready')) return null;
  const hint = (agent: Provider) => (agent === first ? words.agents.relayFirst
    : agent === 'claude' ? words.agents.relayClaude(signedIn)
    : status[agent] === 'ready' ? words.agents.relayReady : words.agents.relaySignedOut);
  const move = (agent: Provider, by: -1 | 1) => useSessions.getState().setPreferences({ providerFallbackOrder: movedAgent(preferences, shown, agent, by) });
  return (
    <section className="cp-prefs__group" id="setting-providerFallbackOrder" aria-label={words.agents.relays}>
      <h4 className="cp-prefs__group-title">{words.agents.relays}</h4>
      <div className="cp-prefs__card">
        {[first, ...shown].map((agent, index) => {
          const name = agentName(agent, preferences);
          const missing = agent === 'claude' ? !signedIn : status[agent] !== 'ready';
          return (
            <div key={agent} className="cp-prefs__row cp-accounts__row cp-accounts__relay" data-missing={missing || undefined}>
              <span className="cp-account__badge cp-provider" data-agent={agent} data-provider={agent} data-missing={missing || undefined} aria-hidden="true"><ProviderLogo provider={agent} /></span>
              <div className="cp-prefs__row-text">
                <span className="cp-prefs__row-title">{name}{index === 0 && <span className="cp-accounts__tag">{words.isDefault}</span>}</span>
                <span className="cp-prefs__row-hint">{hint(agent)}</span>
              </div>
              {index > 0 && (
                <span className="cp-accounts__moves">
                  <button type="button" className="cp-icon-button" aria-label={`${words.agents.moveUp}: ${name}`} title={words.agents.moveUp} disabled={index === 1} onClick={() => move(agent, -1)}><ChevronUpIcon /></button>
                  <button type="button" className="cp-icon-button" aria-label={`${words.agents.moveDown}: ${name}`} title={words.agents.moveDown} disabled={index === shown.length} onClick={() => move(agent, 1)}><ChevronDownIcon /></button>
                </span>
              )}
            </div>
          );
        })}
      </div>
    </section>
  );
}
