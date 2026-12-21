// The other agents in Settings > Accounts: one row each, beside the Claude accounts, with its usage, the default one,
// the order they take over in at Claude's limit, and its sheet (model, tasks and reviews, the custom agent's command).
import { useCallback, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { parseCustomCommand } from '../../shared/custom-command.ts';
import { providerName, WORKER_CLIS, workerKey, workerModelKey, type WorkerCli } from '../../shared/protocol.ts';
import { agentDefault, agentOrder, movedAgent, workerLimit } from '../state/agent-accounts.ts';
import { t } from '../i18n/index.ts';
import { capitalized, resetLabel } from '../lib/format.ts';
import { useSessions } from '../state/sessions.ts';
import { Meter } from './AccountMeter.tsx';
import { AgentMarkIcon, ChevronDownIcon, ChevronUpIcon, GeminiIcon, KimiIcon, MoreIcon, OpenAIIcon, OpenCodeIcon, RemoveIcon, SettingsIcon, StarIcon } from './Icons.tsx';
import { Modal } from './Modal.tsx';
import { Choice, Row } from './PrefsRow.tsx';
import { Switch } from './Switch.tsx';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';

export function AgentLogo({ cli }: { cli: WorkerCli }) {
  return cli === 'gemini' ? <GeminiIcon /> : cli === 'codex' ? <OpenAIIcon /> : cli === 'kimi' ? <KimiIcon /> : cli === 'opencode' ? <OpenCodeIcon /> : <AgentMarkIcon />;
}

function AgentBadge({ cli, missing }: { cli: WorkerCli; missing: boolean }) {
  return <span className="cp-account__badge cp-provider" data-agent={cli} data-provider={cli} data-missing={missing || undefined} aria-hidden="true"><AgentLogo cli={cli} /></span>;
}

function useAgentStatus(cli: WorkerCli) {
  const preferences = useSessions((s) => s.preferences);
  const status = useSessions((s) => s.workerStatus[cli]);
  const details = useSessions((s) => s.workerDetails[cli]);
  const rows = t.settings.prefs.rows;
  const words = rows[workerKey(cli)];
  const limit = status === 'ready' ? workerLimit(details) : null;
  const missing = (): string => {
    if (cli !== 'custom') return words.missing;
    const parsed = parseCustomCommand(preferences.customCommand ?? '');
    return parsed.ok ? rows.customWorker.notFound : rows.customWorker.invalid[parsed.error];
  };
  const hint = status === 'ready' ? t.common.accounts.agents.ready(details?.plan && capitalized(details.plan)) : status === 'signedOut' ? words.signedOut : missing();
  return { preferences, status, details, limit, hint, name: providerName(cli, preferences) };
}

/** The rows of the agents, in the order they take over at Claude's limit; the custom agent only once it has a command. */
export function AgentRows() {
  const order = useSessions((s) => s.preferences.providerFallbackOrder);
  const customCommand = useSessions((s) => s.preferences.customCommand);
  const status = useSessions((s) => s.workerStatus);
  const preferences = useSessions((s) => s.preferences);
  const chosen = agentDefault(preferences, status);
  const shown = agentOrder(order).filter((cli) => cli !== 'custom' || !!customCommand?.trim() || !!status.custom);
  const found = shown.filter((cli) => status[cli]);
  const missing = shown.filter((cli) => !status[cli]);
  return (
    <>
      {found.map((cli, index) => <AgentRow key={cli} cli={cli} isDefault={cli === chosen} first={index === 0} last={index === found.length - 1} />)}
      {missing.map((cli) => <AgentRow key={cli} cli={cli} isDefault={false} first last />)}
    </>
  );
}

function AgentRow({ cli, isDefault, first, last }: { cli: WorkerCli; isDefault: boolean; first: boolean; last: boolean }) {
  const [open, setOpen] = useState(false);
  const [sheet, setSheet] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu);
  const { preferences, status, limit, hint, name } = useAgentStatus(cli);
  const words = t.common.accounts;
  const rows = t.settings.prefs.rows;
  const store = useSessions.getState;
  const pick = (action: () => void) => () => { close(); action(); };
  const move = (by: -1 | 1) => store().setPreferences({ providerFallbackOrder: movedAgent(preferences.providerFallbackOrder, cli, by) });
  return (
    <div className="cp-prefs__row cp-accounts__row" id={`setting-${workerKey(cli)}`} data-default={isDefault || undefined} data-missing={!status || undefined}>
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
        ) : status === 'ready' && <span className="cp-accounts__no-usage">{words.noUsage}</span>}
      </div>
      {status ? (
        <div className="cp-accounts__more" ref={box}>
          <button type="button" className="cp-icon-button" aria-expanded={open} aria-haspopup="menu" aria-label={words.more(name)} title={words.more(name)} onClick={() => (open ? close() : setOpen(true))}><MoreIcon /></button>
          {open && (
            <div className="cp-detail__menu cp-accounts__menu" role="menu" aria-label={words.more(name)} ref={menu} popover="manual">
              {status === 'ready' && !isDefault && <button type="button" role="menuitem" onClick={pick(() => store().setPreferences({ defaultProvider: cli }))}><StarIcon />{words.makeDefault}</button>}
              <button type="button" role="menuitem" onClick={pick(() => setSheet(true))}><SettingsIcon />{words.agents.settings}</button>
              {!first && <button type="button" role="menuitem" onClick={pick(() => move(-1))}><ChevronUpIcon />{words.agents.moveUp}</button>}
              {!last && <button type="button" role="menuitem" onClick={pick(() => move(1))}><ChevronDownIcon />{words.agents.moveDown}</button>}
            </div>
          )}
        </div>
      ) : cli === 'custom' ? (
        <button type="button" className="cp-icon-button" aria-label={words.agents.settings} title={words.agents.settings} onClick={() => setSheet(true)}><SettingsIcon /></button>
      ) : <span />}
      {sheet && <AgentSheet cli={cli} isDefault={isDefault} onClose={() => setSheet(false)} />}
    </div>
  );
}

/** An agent's sheet: its usage, its model, whether sessions may hand it tasks and reviews, and the custom agent's name and command. */
function AgentSheet({ cli, isDefault, onClose }: { cli: WorkerCli; isDefault: boolean; onClose: () => void }) {
  const { preferences, status, details, hint, name } = useAgentStatus(cli);
  const words = t.common.accounts.agents;
  const rows = t.settings.prefs.rows;
  const store = useSessions.getState;
  const modelKey = workerModelKey(cli);
  const chosen = preferences[modelKey];
  const models = details?.models ?? [];
  const limits = status === 'ready' ? details?.limits ?? [] : [];
  const setModel = (model: string) => store().setPreferences({ [modelKey]: model });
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
          {cli === 'custom' && <CustomFields />}
          <Row id={`sheet-${modelKey}`} icon={<AgentLogo cli={cli} />} title={words.model} hint={words.modelHint}>
            {models.length ? (
              <select aria-labelledby={`setting-sheet-${modelKey}-title`} value={chosen} onChange={(event) => setModel(event.target.value)}>
                <option value="">{rows[modelKey].placeholder}</option>
                {models.map((model) => <option key={model.id} value={model.id}>{model.name}</option>)}
                {chosen && !models.some((model) => model.id === chosen) && <option value={chosen}>{chosen}</option>}
              </select>
            ) : <SavedInput label={`setting-sheet-${modelKey}-title`} value={chosen} placeholder={rows[modelKey].placeholder} maxLength={100} onSave={setModel} />}
          </Row>
          <Row id={`sheet-${workerKey(cli)}`} icon={<SettingsIcon />} title={words.delegate} hint={words.delegateHint}>
            <Switch checked={preferences[workerKey(cli)]} label={words.delegate} onChange={(on) => store().setPreferences({ [workerKey(cli)]: on })} />
          </Row>
        </div>
        <p className="cp-muted">{words.claudeOnly}</p>
        <div className="cp-form__actions">
          {cli === 'custom' && <button type="button" className="cp-button" data-variant="danger" onClick={() => { store().setPreferences({ customCommand: '', customName: '' }); onClose(); }}><RemoveIcon />{words.removeCustom}</button>}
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

function CustomFields() {
  const preferences = useSessions((s) => s.preferences);
  const rows = t.settings.prefs.rows;
  const store = useSessions.getState;
  return (
    <>
      <Row id="customName" icon={<AgentMarkIcon />} title={rows.customName.title} hint={rows.customName.hint}>
        <SavedInput label="setting-customName-title" value={preferences.customName ?? ''} placeholder={rows.customName.placeholder} maxLength={30} onSave={(customName) => store().setPreferences({ customName })} />
      </Row>
      <Row id="customCommand" wide icon={<SettingsIcon />} title={rows.customCommand.title} hint={rows.customCommand.hint}>
        <SavedInput label="setting-customCommand-title" mono value={preferences.customCommand ?? ''} placeholder={rows.customCommand.placeholder} maxLength={1000} onSave={(customCommand) => store().setPreferences({ customCommand })} />
      </Row>
    </>
  );
}

/** The add-an-account dialog's agents: those found, the ones to install, and the custom agent's name and command. */
export function AddAgent({ onDone, onBack }: { onDone: () => void; onBack: () => void }) {
  const status = useSessions((s) => s.workerStatus);
  const preferences = useSessions((s) => s.preferences);
  const [customName, setCustomName] = useState(preferences.customName ?? '');
  const [command, setCommand] = useState(preferences.customCommand ?? '');
  const words = t.common.accounts;
  const rows = t.settings.prefs.rows;
  const parsed = parseCustomCommand(command);
  const error = command.trim() && !parsed.ok ? rows.customWorker.invalid[parsed.error] : null;
  const add = () => {
    if (!parsed.ok) return;
    useSessions.getState().setPreferences({ customName: customName.trim(), customCommand: command.trim(), customWorker: true });
    onDone();
  };
  return (
    <div className="cp-agent-sheet">
      <div className="cp-prefs__card">
        {WORKER_CLIS.filter((cli) => cli !== 'custom').map((cli) => (
          <div key={cli} className="cp-prefs__row cp-accounts__row" data-missing={!status[cli] || undefined}>
            <AgentBadge cli={cli} missing={!status[cli]} />
            <div className="cp-prefs__row-text">
              <span className="cp-prefs__row-title">{providerName(cli, preferences)}</span>
              <span className="cp-prefs__row-hint">{status[cli] ? words.agents.inList : rows[workerKey(cli)].missing}</span>
            </div>
          </div>
        ))}
      </div>
      <form className="cp-form cp-accounts__form" onSubmit={(event) => { event.preventDefault(); add(); }}>
        <h3 className="cp-prefs__group-title">{words.agents.custom}</h3>
        <p className="cp-muted">{words.agents.customText}</p>
        <label>
          {rows.customName.title}
          <input value={customName} maxLength={30} placeholder={rows.customName.placeholder} spellCheck={false} onChange={(event) => setCustomName(event.target.value)} />
        </label>
        <label>
          {rows.customCommand.title}
          <input className="cp-agent-sheet__command" value={command} maxLength={1000} placeholder={rows.customCommand.placeholder} spellCheck={false} autoCapitalize="off" autoCorrect="off" onChange={(event) => setCommand(event.target.value)} />
        </label>
        <p className="cp-muted" role={error ? 'alert' : undefined}>{error ?? rows.customCommand.hint}</p>
        <div className="cp-form__actions">
          <button type="button" className="cp-button" data-variant="quiet" onClick={onBack}>{words.back}</button>
          <button type="submit" className="cp-button" data-variant="primary" disabled={!parsed.ok}>{words.agents.addCustom(customName.trim() || words.agents.custom)}</button>
        </div>
      </form>
    </div>
  );
}

/** What the stopped sessions do once no Claude account has room left: ask, or go on with the first agent of the list. */
export function AgentLimitRow() {
  const status = useSessions((s) => s.workerStatus);
  const go = useSessions((s) => s.preferences.providerFallback);
  const words = t.common.accounts.agents;
  if (!WORKER_CLIS.some((cli) => status[cli] === 'ready')) return null;
  return (
    <Row id="providerFallback" icon={<AgentMarkIcon />} title={words.atLimit} hint={words.atLimitHint}>
      <Choice labelledBy="setting-providerFallback-title" value={go ? 'go' : 'ask'} options={[['ask', words.ask], ['go', words.go]]} onChange={(value) => useSessions.getState().setPreferences({ providerFallback: value === 'go' })} />
    </Row>
  );
}
