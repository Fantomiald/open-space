import { type RefObject, createContext, use, useCallback, useId, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { runsClaude } from '../../shared/api-accounts.ts';
import { accountMoved, needsSignIn, EFFORTS, PERMISSION_MODES, providerCan, agentClis, agentOn, agentModel, type AccountInfo, type Effort, type PermissionMode, type TuneChange, type WorkerCli, type WorkerLimit, type WorkerOption } from '../../shared/protocol.ts';
import { isEffortOption, isSpeedOption, switchOf } from '../../shared/agent-options.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { usageLevel } from '../lib/format.ts';
import { SMALL_SCREEN, useMedia } from '../lib/media.ts';
import { modeLabel, models } from '../state/labels.ts';
import { commandsIn, useSessions } from '../state/sessions.ts';
import { homeOf } from '../state/machines.ts';
import { BackIcon, BranchIcon, CheckIcon, ChevronDownIcon, ChevronRightIcon, FastIcon, PlusIcon, SearchIcon, TuneIcon, UltracodeIcon } from './Icons.tsx';
import { useDismiss } from './useDismiss.ts';
import { amountText, uncountedMark } from '../state/account-spend.ts';
import { AccountBadge, accountName, keyModels, useDefaultAccount, usageOf } from './Accounts.tsx';
import { AgentBadge } from './AgentBadge.tsx';
import { workerLimit } from '../state/agent-accounts.ts';
import { usePanelAbove } from './usePanelAbove.ts';
import { agentName } from '../state/agent-name.ts';
import { limitWindowShort, shortestLimit } from '../state/agent-usage.ts';
import { Fibre } from './Fibre.tsx';

/** What the menu shows: a session's own settings, or those a new session will start with. */
export interface Tuning {
  model: string; effort?: Effort; ultracode?: boolean; fastMode?: boolean; fastModeBlocked?: string; permissionMode: PermissionMode;
  /** on an agent: its own options as its session has them now, and what was chosen for those it has not said yet */
  agentOptions?: WorkerOption[]; chosen?: Record<string, string>;
  /** the model the session is really on, when it said so */
  activeModel?: string;
}

/** The launcher's choice of a branch of its own for the new session (a folder in a git repository only). */
export interface Isolation { isolated: boolean; onChange: (isolated: boolean) => void }

/** The Claude account the session runs on (or the new one will), when there are two or more. */
export interface AccountChoice { id: string; onChange: (id: string) => void; started?: boolean }

/**
 * Who the session runs on (or the new one will): Claude, or another agent found and on; `started`: a switch, not a start;
 * `blocked`: why it cannot change here (a folder not trusted), shown under the agents, greyed.
 */
export interface ProviderChoice { value: WorkerCli | 'claude'; onChange: (value: WorkerCli | 'claude') => void; started?: boolean; blocked?: string }

const NO_LIMITS: readonly WorkerLimit[] = [];
const limitPercent = (limit: WorkerLimit) => (limit.resetsAt <= Date.now() ? 0 : Math.round(limit.percent));
const NO_MODELS: readonly { id: string; name: string }[] = [];
const NO_ACCOUNTS: readonly AccountInfo[] = [];
/** The machine of the session the menu is for (none: this computer): its models and agents, and no account. */
export const TuneMachine = createContext<string | undefined>(undefined);
const NO_OPTIONS: readonly WorkerOption[] = [];
/** how many values an option shows side by side; more open a list */
const INLINE_VALUES = 6;
const INLINE_NAME = 9;
type Side = 'account' | 'model' | `option:${string}`;
export function TuneMenu({ tuning, cwd, onChange, compact = false, isolation, account, provider, title }: { tuning: Tuning; cwd: string; onChange: (change: TuneChange) => void; compact?: boolean; isolation?: Isolation; account?: AccountChoice; provider?: ProviderChoice; title?: string }) {
  const machine = use(TuneMachine);
  const workerStatus = useSessions((s) => homeOf(s, { machine }).workerStatus);
  const preferences = useSessions((s) => homeOf(s, { machine }).preferences ?? s.preferences);
  const who = provider?.value;
  const agents = provider ? agentClis(preferences).filter((cli) => (workerStatus[cli] && agentOn(cli, preferences)) || cli === who) : [];
  const catalog = useSessions((s) => homeOf(s, { machine }).models);
  const accounts = useSessions((s) => (machine ? NO_ACCOUNTS : s.accounts));
  const sheeted = useMedia(SMALL_SCREEN);
  const agent = who && who !== 'claude' ? who : null;
  const agentModels = useSessions((s) => (agent ? homeOf(s, { machine }).workerDetails[agent]?.models : undefined)) ?? NO_MODELS;
  const settingModel = useSessions((s) => (agent ? agentModel(agent, homeOf(s, { machine }).preferences ?? s.preferences) : ''));
  const knownOptions = useSessions((s) => (agent ? homeOf(s, { machine }).workerDetails[agent]?.options : undefined)) ?? NO_OPTIONS;
  const agentOptions = agent ? tuning.agentOptions ?? knownOptions : NO_OPTIONS;
  const currentOf = (option: WorkerOption) => {
    const chosen = tuning.agentOptions ? undefined : tuning.chosen?.[option.id];
    return chosen && option.values.some((value) => value.id === chosen) ? chosen : option.current;
  };
  const agentEffort = agentOptions.find(isEffortOption);
  const agentSwitches = agentOptions.flatMap((option) => { const values = option === agentEffort ? null : switchOf(option); return values ? [{ option, ...values }] : []; });
  const agentChoices = agentOptions.filter((option) => option !== agentEffort && !agentSwitches.some((each) => each.option === option));
  const inline = (option: WorkerOption) => option.values.length <= INLINE_VALUES && option.values.every((value) => value.name.length <= INLINE_NAME);
  const choose = (option: WorkerOption, value: string) => { if (value !== currentOf(option)) onChange({ options: { [option.id]: value } }); };
  const several = !!account && accounts.length + agents.length > 1;
  const accountShown = account && !agent && accounts.length > 1 ? accounts.find((each) => each.id === account.id) : undefined;
  const ownAccount = account ? accounts.find((each) => each.id === account.id) : undefined;
  const api = agent ? undefined : ownAccount?.api;
  const ownModels = api && !runsClaude(api) ? keyModels(api.models) : null;
  // Claude Code names ultracode in /effort's hint only when it is offered (dynamic workflows on, in its /config)
  const effortHint = useSessions((s) => commandsIn(s, cwd, machine).find((command) => command.name === 'effort')?.argumentHint);
  const ultracodeOffered = !!tuning.ultracode || effortHint === undefined || effortHint.includes('ultracode');
  const [open, setOpen] = useState(false);
  const [side, setSide] = useState<Side | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const close = useCallback(() => { setOpen(false); setSide(null); }, []);
  useDismiss(open, box, close);
  usePanelAbove(open && !sheeted, box, panel);
  const sheet = useRef<HTMLDivElement>(null);
  const accountRow = useRef<HTMLButtonElement>(null);
  const modelRow = useRef<HTMLButtonElement>(null);
  const optionRow = useRef<HTMLButtonElement | null>(null);
  const sideBox = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const list = sideBox.current, row = (side === 'model' ? modelRow : side === 'account' ? accountRow : optionRow).current, frame = panel.current;
    if (!side || sheeted || !list || !row || !frame) return;
    const place = () => {
      const gap = 8, screen = document.documentElement;
      const box = frame.getBoundingClientRect(), line = row.getBoundingClientRect();
      list.style.setProperty('--accounts-max', `${Math.max(160, screen.clientHeight - 2 * gap)}px`);
      const top = Math.max(gap, Math.min(line.top, screen.clientHeight - gap - list.offsetHeight));
      list.style.setProperty('--accounts-top', `${Math.round(top - box.top)}px`);
      const pane = frame.dataset.pane ? document.getElementById(frame.dataset.pane)?.closest('.cp-detail, .cp-launcher')?.getBoundingClientRect() : undefined;
      list.dataset.side = box.right + gap + list.offsetWidth <= Math.min(screen.clientWidth, pane?.right ?? Number.POSITIVE_INFINITY) - gap ? 'right' : 'left';
    };
    place();
    const observer = new ResizeObserver(place);
    observer.observe(list);
    return () => observer.disconnect();
  }, [side, sheeted]);
  useLayoutEffect(() => { if (open && sheeted) sheet.current?.showPopover?.(); }, [open, sheeted]);
  const panelId = useId();
  const chipId = `${panelId}-chip`;
  const words = t.composer.tune;
  const agentChosen = tuning.model || settingModel;
  const agentActive = agent && !agentChosen && tuning.activeModel && agentModels.some((each) => each.id === tuning.activeModel) ? tuning.activeModel : '';
  const chosen = agent ? agentChosen || agentActive : tuning.model || 'default';
  const choices: { value: string; label: string; description?: string; efforts: readonly Effort[]; fast?: boolean }[] = agent
    ? [{ value: '', label: words.agentDefault, efforts: [] }, ...agentModels.map((each) => ({ value: each.id, label: each.name, efforts: [] }))]
    : ownModels
    ? ownModels.map(([value, label]) => ({ value, label, efforts: EFFORTS }))
    : catalog.length
    ? catalog
    : models().map(([value, label]) => ({ value: value || 'default', label, efforts: EFFORTS }));
  // a model given by its full name, or not offered any more, stays shown as it is
  const options = choices.some((choice) => choice.value === chosen) ? choices : [...choices, { value: chosen, label: chosen, efforts: EFFORTS }];
  const model = options.find((choice) => choice.value === chosen)!;
  // kept in sight while on, so that it can be turned off on a model that does not take it
  const fastOffered = !!tuning.fastMode || (!ownModels && (!catalog.length || !!model.fast));
  // the slider goes from the default effort ('') to the highest the model takes
  const steps: (Effort | '')[] = ['', ...model.efforts];
  const effort = tuning.effort && model.efforts.includes(tuning.effort) ? tuning.effort : '';
  const effortName = (value: Effort | '') => (value ? words.efforts[value] : words.defaultEffort);
  const stepName = (value: Effort | '') => (value ? words.effortSteps[value] : words.defaultEffort);
  const agentLimit = useSessions((s) => (agent ? shortestLimit(homeOf(s, { machine }).workerDetails[agent]?.limits ?? NO_LIMITS) : null));
  const agentUsage = agentLimit ? `${limitWindowShort(agentLimit.windowMinutes)} · ${t.common.percent(limitPercent(agentLimit))}` : '';
  const mode = words.modes[tuning.permissionMode].toLowerCase();
  const efforts = providerCan(who, 'effort'), fastModes = providerCan(who, 'fastMode'), ultracodes = providerCan(who, 'ultracode');
  const agentLabel = agent ? [agentName(agent, preferences), chosen && (agentModels.find((each) => each.id === chosen)?.name ?? chosen)].filter(Boolean).join(' · ') : '';
  const agentLevel = agentEffort ? currentOf(agentEffort) : '';
  const agentFast = agentSwitches.some((each) => isSpeedOption(each.option) && currentOf(each.option) === each.on);
  const sideOption = side?.startsWith('option:') ? agentChoices.find((option) => `option:${option.id}` === side) : undefined;
  const summary = [accountShown && accountName(accountShown), agent ? agentLabel : shortModelName(model), efforts && model.efforts.length > 0 && effortName(effort), agentLevel, mode, agentFast && words.fast, ultracodes && tuning.ultracode && words.ultracode, fastModes && tuning.fastMode && words.fast].filter(Boolean).join(' · ');
  const allowed = (each: AccountInfo) => !account?.started || each.id === account.id || runsClaude(each.api) === runsClaude(ownAccount?.api);
  const chooseAccount = (id: string) => { if (agent) provider?.onChange('claude'); if (id !== account?.id) account?.onChange(id); setSide(null); };
  const chooseAgent = (each: WorkerCli) => { if (provider && !provider.blocked && provider.value !== each) provider.onChange(each); setSide(null); };
  const back = sheeted ? () => setSide(null) : undefined;
  const sideList = side === 'account' && account && several
    ? <AccountList box={sideBox} current={agent ? null : account.id} allowed={allowed} onChoose={chooseAccount} agents={agents} agent={agent} blocked={provider?.blocked} switches={!!provider?.started} onChooseAgent={chooseAgent} onBack={back} onAdd={close} />
    : side === 'model' && (!agent || agentModels.length > 0) ? (
      <div ref={sideBox} className="cp-tune__accounts cp-tune__models" role="radiogroup" aria-label={words.model}>
        {back && <button type="button" className="cp-tune__back" onClick={back}><BackIcon />{words.back}</button>}
        <div className="cp-tune__account-list">
          {options.map((choice) => {
            const hint = modelHint(choice);
            return (
              <button
                key={choice.value} type="button" role="radio" aria-checked={choice.value === chosen} className="cp-tune__model" data-hint={hintSize(hint)}
                onClick={() => { onChange({ model: choice.value === 'default' ? '' : choice.value }); setSide(null); }}
              >
                <span className="cp-tune__model-name">{shortModelName(choice)}</span>
                {hint && <span className="cp-tune__model-hint">{hint}</span>}
                {choice.value === chosen && <CheckIcon />}
              </button>
            );
          })}
        </div>
      </div>
    ) : sideOption ? (
      <div ref={sideBox} className="cp-tune__accounts cp-tune__models" role="radiogroup" aria-label={sideOption.name}>
        {back && <button type="button" className="cp-tune__back" onClick={back}><BackIcon />{words.back}</button>}
        <div className="cp-tune__account-list">
          {sideOption.values.map((value) => (
            <button
              key={value.id} type="button" role="radio" aria-checked={value.id === currentOf(sideOption)} className="cp-tune__model" data-hint={hintSize(value.description)}
              onClick={() => { choose(sideOption, value.id); setSide(null); }}
            >
              <span className="cp-tune__model-name">{value.name}</span>
              {value.description && <span className="cp-tune__model-hint">{value.description}</span>}
              {value.id === currentOf(sideOption) && <CheckIcon />}
            </button>
          ))}
        </div>
      </div>
    ) : null;

  const settings = (
    <div className="cp-tune__main">
      {sheeted && <p className="cp-tune__title">{words.sheetNew}{title && <span className="cp-tune__subtitle">{title}</span>}</p>}
      {several && ownAccount && (
        <section className="cp-tune__section">
          <p className="cp-tune__heading">{words.account}</p>
          <button ref={accountRow} type="button" className="cp-tune__account" aria-expanded={side === 'account'} onPointerEnter={(e) => { if (e.pointerType === 'mouse') setSide('account'); }} onClick={() => setSide(side === 'account' ? null : 'account')}>
            {agent ? <AgentBadge cli={agent} missing={!workerStatus[agent]} /> : <AccountBadge account={ownAccount} />}
            <span className="cp-tune__account-name">{agent ? agentName(agent, preferences) : accountName(ownAccount)}{!agent && uncountedMark(ownAccount) && <small>{uncountedMark(ownAccount)}</small>}</span>
            <span className="cp-tune__account-usage">{agent ? agentUsage : shortUsage(ownAccount)}</span>
            <ChevronRightIcon />
          </button>
        </section>
      )}
      {machine && provider && <RunsOn provider={provider} agents={agents} />}
      {agent && agentModels.length === 0 && (
        <section className="cp-tune__section">
          <p className="cp-tune__heading">{words.model}</p>
          <label className="cp-tune__find">
            <input key={agentChosen} type="text" defaultValue={agentChosen} maxLength={100} placeholder={words.agentDefault} aria-label={words.model} autoComplete="off" spellCheck={false} onBlur={(e) => { if (e.target.value.trim() !== agentChosen) onChange({ model: e.target.value.trim() }); }} onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); e.currentTarget.blur(); } }} />
          </label>
          {provider?.started && <p className="cp-tune__note">{words.agentModelNext}</p>}
        </section>
      )}
      {(!agent || agentModels.length > 0) && (
        <section className="cp-tune__section">
          <p className="cp-tune__heading">{words.model}</p>
          <button ref={modelRow} type="button" className="cp-tune__account" aria-expanded={side === 'model'} onPointerEnter={(e) => { if (e.pointerType === 'mouse') setSide('model'); }} onClick={() => setSide(side === 'model' ? null : 'model')}>
            <span className="cp-tune__account-name">{shortModelName(model)}</span>
            <span className="cp-tune__account-usage">{agent ? '' : modelHint(model)}</span>
            <ChevronRightIcon />
          </button>
          {agent && provider?.started && <p className="cp-tune__note">{words.agentModelNext}</p>}
        </section>
      )}
      {efforts && steps.length > 1 && (
        <section className="cp-tune__section">
          <p className="cp-tune__heading" id={`${panelId}-effort`}>{words.effort}</p>
          <div className="cp-tune__modes cp-tune__efforts" role="radiogroup" aria-labelledby={`${panelId}-effort`}>
            {steps.map((step) => (
              <button key={step || 'auto'} type="button" role="radio" aria-checked={step === effort} onClick={() => onChange({ effort: step })}>{stepName(step)}</button>
            ))}
          </div>
        </section>
      )}
      {agentEffort && (
        <section className="cp-tune__section">
          <p className="cp-tune__heading" id={`${panelId}-effort`}>{words.effort}</p>
          <div className="cp-tune__modes cp-tune__efforts" role="radiogroup" aria-labelledby={`${panelId}-effort`}>
            {agentEffort.values.map((value) => (
              <button key={value.id} type="button" role="radio" aria-checked={value.id === agentLevel} title={value.description ?? value.name} onClick={() => choose(agentEffort, value.id)}>{levelName(value.id)}</button>
            ))}
          </div>
        </section>
      )}
      {agentChoices.map((option) => (
        <section className="cp-tune__section" key={option.id}>
          <p className="cp-tune__heading" id={`${panelId}-${option.id}`}>{option.name}</p>
          {inline(option) ? (
            <div className="cp-tune__modes cp-tune__options" role="radiogroup" aria-labelledby={`${panelId}-${option.id}`}>
              {option.values.map((value) => (
                <button key={value.id} type="button" role="radio" aria-checked={value.id === currentOf(option)} title={value.description ?? value.name} onClick={() => choose(option, value.id)}>{value.name}</button>
              ))}
            </div>
          ) : (
            <button ref={side === `option:${option.id}` ? optionRow : undefined} type="button" className="cp-tune__account" aria-expanded={side === `option:${option.id}`} onClick={() => setSide(side === `option:${option.id}` ? null : `option:${option.id}`)}>
              <span className="cp-tune__account-name">{option.values.find((value) => value.id === currentOf(option))?.name ?? currentOf(option)}</span>
              <ChevronRightIcon />
            </button>
          )}
        </section>
      ))}
      <section className="cp-tune__section">
        <p className="cp-tune__heading" id={`${panelId}-modes`}>{words.permissions}</p>
        <div className="cp-tune__modes" role="radiogroup" aria-labelledby={`${panelId}-modes`}>
          {PERMISSION_MODES.map((each) => (
            <button key={each} type="button" role="radio" aria-checked={tuning.permissionMode === each} title={modeLabel(each)} onClick={() => onChange({ permissionMode: each })}>
              {words.modes[each]}
            </button>
          ))}
        </div>
      </section>
      <div className="cp-tune__switches">
        {isolation && (
          <label className="cp-tune__switch cp-tune__isolate" data-on={isolation.isolated || undefined}>
            <span><BranchIcon /><strong>{t.branches.launcher.title}</strong></span>
            <input type="checkbox" role="switch" checked={isolation.isolated} aria-checked={isolation.isolated} onChange={(e) => isolation.onChange(e.target.checked)} />
          </label>
        )}
        {agentSwitches.map(({ option, on, off }) => (
          <label key={option.id} className={isSpeedOption(option) ? 'cp-tune__switch cp-fast' : 'cp-tune__switch'} data-on={currentOf(option) === on || undefined}>
            <span>{isSpeedOption(option) && <FastIcon />}<strong>{isSpeedOption(option) ? capitalized(words.fast) : option.name}</strong></span>
            <input type="checkbox" role="switch" checked={currentOf(option) === on} aria-checked={currentOf(option) === on} onChange={(e) => choose(option, e.target.checked ? on : off)} />
          </label>
        ))}
        {fastModes && fastOffered && (
          <label className="cp-tune__switch cp-fast" data-on={tuning.fastMode || undefined}>
            <span><FastIcon /><strong>{capitalized(words.fast)}</strong></span>
            <input type="checkbox" role="switch" checked={!!tuning.fastMode} aria-checked={!!tuning.fastMode} aria-describedby={tuning.fastMode && tuning.fastModeBlocked ? `${panelId}-fast` : undefined} onChange={(e) => onChange({ fastMode: e.target.checked })} />
          </label>
        )}
        {fastModes && tuning.fastMode && tuning.fastModeBlocked && <p className="cp-tune__note" id={`${panelId}-fast`}>{fastNote(tuning.fastModeBlocked)}</p>}
        {ultracodes && ultracodeOffered && (
          <label className="cp-tune__switch cp-ultracode" data-on={tuning.ultracode || undefined}>
            <span><UltracodeIcon /><strong>{words.ultracode}</strong></span>
            <input type="checkbox" role="switch" checked={!!tuning.ultracode} aria-checked={!!tuning.ultracode} onChange={(e) => onChange({ ultracode: e.target.checked })} />
          </label>
        )}
      </div>
    </div>
  );

  return (
    <div className="cp-tune" ref={box} data-effort={(agent ? agentLevel : effort) || 'auto'} data-ultracode={tuning.ultracode || undefined}>
      {compact ? (
        <Tooltip text={summary}>
          <button
            type="button" id={chipId} className="cp-icon-button cp-tune__chip" data-variant="outlined" aria-expanded={open} aria-controls={panelId}
            aria-label={`${words.title}: ${summary}`} onClick={() => (open ? close() : setOpen(true))}
          >{agent ? <AgentBadge cli={agent} missing={false} /> : accountShown ? <AccountBadge account={accountShown} /> : <TuneIcon />}{tuning.ultracode && <Fibre />}</button>
        </Tooltip>
      ) : (
        <button type="button" id={chipId} className="cp-button cp-tune__chip" data-agent={agent ?? undefined} aria-expanded={open} aria-controls={panelId} aria-label={summary} title={summary} onClick={() => (open ? close() : setOpen(true))}>
          {agent ? <AgentBadge cli={agent} missing={false} /> : accountShown && <AccountBadge account={accountShown} />}
          {ultracodes && tuning.ultracode && <span className="cp-tune__ultracode"><UltracodeIcon /></span>}
          {((fastModes && tuning.fastMode) || agentFast) && <span className="cp-tune__fast"><FastIcon /></span>}
          <span className="cp-tune__summary">
            {agent ? agentLabel : shortModelName(model)}
            {efforts && model.efforts.length > 0 && effort && <span className="cp-muted"> · <span className="cp-tune__level">{effortName(effort)}</span></span>}
            {agentLevel && <span className="cp-muted"> · <span className="cp-tune__level">{agentLevel}</span></span>}
            <span className="cp-tune__mode"> · {mode}</span>
          </span>
          <ChevronDownIcon />
          {tuning.ultracode && <Fibre />}
        </button>
      )}
      {open && !sheeted && (
        <div ref={panel} className="cp-tune__panel cp-popup" popover="manual" id={panelId} role="group" aria-label={words.title} data-accounts={sideList ? true : undefined} data-pane={chipId}>
          {settings}
          {sideList}
          {tuning.ultracode && <Fibre />}
        </div>
      )}
      {open && sheeted && (
        <div ref={sheet} className="cp-tune__overlay" popover="manual" onClick={(e) => { if (e.target === e.currentTarget) close(); }}>
          <div className="cp-tune__sheet" id={panelId} role="dialog" aria-label={title ? `${words.sheetNew}: ${title}` : words.sheetNew}>
            {sideList ?? settings}
          </div>
        </div>
      )}
    </div>
  );
}

/** A machine shows no account: its agents are picked here. */
function RunsOn({ provider, agents }: { provider: ProviderChoice; agents: readonly WorkerCli[] }) {
  const machine = use(TuneMachine);
  const status = useSessions((s) => homeOf(s, { machine }).workerStatus);
  const preferences = useSessions((s) => homeOf(s, { machine }).preferences ?? s.preferences);
  const id = useId();
  if (!agents.length) return null;
  const words = t.composer.tune;
  return (
    <section className="cp-tune__section">
      <p className="cp-tune__heading" id={id}>{words.runsOn}</p>
      <div className="cp-tune__modes" role="radiogroup" aria-labelledby={id}>
        {(['claude', ...agents] as const).map((each) => (
          <button
            key={each} type="button" role="radio" aria-checked={provider.value === each}
            disabled={each !== 'claude' && (!!provider.blocked || status[each] !== 'ready')} onClick={() => { if (provider.value !== each) provider.onChange(each); }}
          >
            {agentName(each, preferences)}
          </button>
        ))}
      </div>
      {provider.blocked && <p className="cp-tune__note">{provider.blocked}</p>}
    </section>
  );
}

function AccountList({ box, current, allowed, onChoose, agents, agent, blocked, switches, onChooseAgent, onBack, onAdd }: { box: RefObject<HTMLDivElement | null>; current: string | null; allowed: (account: AccountInfo) => boolean; onChoose: (id: string) => void; agents: readonly WorkerCli[]; agent: WorkerCli | null; blocked?: string; switches: boolean; onChooseAgent: (cli: WorkerCli) => void; onBack?: () => void; onAdd: () => void }) {
  const accounts = useSessions((s) => s.accounts);
  const chosen = useDefaultAccount();
  const preferences = useSessions((s) => s.preferences);
  const [query, setQuery] = useState('');
  const words = t.composer.tune;
  const shown = useMemo(() => {
    const wanted = query.trim().toLowerCase();
    const sorted = [...accounts].sort((a, b) => Number(b.id === chosen) - Number(a.id === chosen));
    return wanted ? sorted.filter((each) => [accountName(each), each.email ?? '', each.plan ?? ''].some((text) => text.toLowerCase().includes(wanted))) : sorted;
  }, [accounts, chosen, query]);
  const wanted = query.trim().toLowerCase();
  const shownAgents = agents.filter((cli) => agentName(cli, preferences).toLowerCase().includes(wanted));
  const add = () => { onAdd(); useSessions.getState().openSettings(true, 'accounts'); };
  return (
    <div ref={box} className="cp-tune__accounts" role="radiogroup" aria-label={t.common.accounts.session}>
      {onBack && (
        <button type="button" className="cp-tune__back" onClick={onBack}><BackIcon />{words.back}</button>
      )}
      <label className="cp-tune__find">
        <SearchIcon />
        <input type="search" value={query} placeholder={words.findAccount} aria-label={words.findAccount} autoComplete="off" spellCheck={false} autoFocus onChange={(e) => setQuery(e.target.value)} />
      </label>
      <div className="cp-tune__account-list">
        {shown.map((each) => (
          <button
            key={each.id} type="button" role="radio" aria-checked={each.id === current} className="cp-tune__account-row"
            disabled={needsSignIn(each) || !allowed(each)} title={each.email ?? undefined} onClick={() => onChoose(each.id)}
          >
            <AccountBadge account={each} />
            <span className="cp-tune__account-name">{accountName(each)}{accountMoved(each) && <small>{t.common.accounts.movedShort}</small>}{uncountedMark(each) && <small>{uncountedMark(each)}</small>}</span>
            <AccountUsage account={each} />
          </button>
        ))}
        {shownAgents.map((cli) => <AgentRow key={cli} cli={cli} checked={cli === agent} blocked={blocked} switches={switches} onChoose={() => onChooseAgent(cli)} />)}
        {!shown.length && !shownAgents.length && <p className="cp-tune__empty">{words.noAccount}</p>}
      </div>
      {blocked && shownAgents.length > 0 && <p className="cp-tune__note">{blocked}</p>}
      <button type="button" className="cp-tune__add" onClick={add}><PlusIcon />{t.common.accounts.add}</button>
    </div>
  );
}

/** The end of an account's row: what a key spent, else how full its plan is. */
function AccountUsage({ account }: { account: AccountInfo }) {
  if (account.api) return <span className="cp-tune__account-usage">{amountText(account)}</span>;
  if (needsSignIn(account)) return <span className="cp-tune__account-usage">{account.expired ? t.common.accounts.expired : t.common.accounts.signedOut}</span>;
  const usage = usageOf(account);
  const level = usage?.fiveHour ?? usage?.week ?? null;
  if (level === null) return <span className="cp-tune__account-usage">-</span>;
  return (
    <>
      <progress className="cp-meter" data-level={usageLevel(level / 100)} value={level} max={100} />
      <span className="cp-tune__account-usage">{t.common.percent(level)}</span>
    </>
  );
}

function AgentRow({ cli, checked, blocked, switches, onChoose }: { cli: WorkerCli; checked: boolean; blocked?: string; switches: boolean; onChoose: () => void }) {
  const status = useSessions((s) => s.workerStatus[cli]);
  const limit = workerLimit(useSessions((s) => s.workerDetails[cli]));
  const name = agentName(cli, useSessions((s) => s.preferences));
  const words = t.composer.tune;
  const ready = status === 'ready';
  return (
    <button
      type="button" role="radio" aria-checked={checked} className="cp-tune__account-row" disabled={!ready || !!blocked}
      title={blocked ?? (ready ? (switches && !checked ? words.providerSwitch : undefined) : words.providerSignedOut(name))} onClick={onChoose}
    >
      <AgentBadge cli={cli} missing={!status} />
      <span className="cp-tune__account-name">{name}</span>
      {ready && limit && <progress className="cp-meter" data-level={usageLevel(limit.percent / 100)} value={Math.round(limit.percent)} max={100} />}
      <span className="cp-tune__account-usage">{!ready ? t.common.accounts.signedOut : limit ? t.common.percent(Math.round(limit.percent)) : ''}</span>
    </button>
  );
}

const shortUsage = (account: AccountInfo) => {
  if (account.api) return amountText(account);
  const usage = usageOf(account);
  if (!usage) return '';
  return usage.fiveHour !== null ? `5 h · ${t.common.percent(usage.fiveHour)}` : t.common.percent(usage.week ?? 0);
};

const SHORT_HINT = 24;

const hintSize = (hint: string | undefined) => (!hint ? undefined : hint.length > SHORT_HINT ? 'long' : 'short');

const modelHint = (choice: { value: string; label: string; description?: string }) => {
  const hints = t.composer.tune.modelHints;
  if (choice.value === 'default') return choice.description?.split(' · ')[0] ?? '';
  const family = (Object.keys(hints) as (keyof typeof hints)[]).find((name) => `${choice.value} ${choice.label}`.toLowerCase().includes(name));
  return family ? hints[family] : choice.description ?? '';
};

const capitalized = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

/** Why Claude Code does not serve fast mode (Session.onFastMode), as it says it; a reason it adds later reads as "not for now". */
const fastNote = (blocked: string) => {
  const notes: Record<string, string> = t.composer.tune.fastBlocked;
  return notes[blocked] ?? t.composer.tune.fastBlocked.unknown;
};

/** "Opus 5.5", and Snowkite's short name for Claude Code's default: its own ("Default (recommended)") is long for a chip. */
/** An agent's effort step, worded as Claude's when it is one of them. */
const levelName = (id: string) => ((EFFORTS as readonly string[]).includes(id) ? t.composer.tune.effortSteps[id as Effort] : id);

const shortModelName = (choice: { value: string; label: string }) => (choice.value === 'default' ? t.session.models.default : choice.label.replace(/\s*\(.*\)$/, ''));
