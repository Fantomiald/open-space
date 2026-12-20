import { type CSSProperties, type RefObject, useCallback, useId, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { runsClaude } from '../../shared/api-accounts.ts';
import { accountMoved, EFFORTS, PERMISSION_MODES, providerCan, providerName, WORKER_CLIS, workerModelKey, type AccountInfo, type Effort, type PermissionMode, type TuneChange, type WorkerCli } from '../../shared/protocol.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { usageLevel } from '../lib/format.ts';
import { SMALL_SCREEN, useMedia } from '../lib/media.ts';
import { modeLabel, models } from '../state/labels.ts';
import { useSessions } from '../state/sessions.ts';
import { BackIcon, BranchIcon, CheckIcon, ChevronDownIcon, ChevronRightIcon, FastIcon, PlusIcon, SearchIcon, TuneIcon, UltracodeIcon } from './Icons.tsx';
import { useDismiss } from './useDismiss.ts';
import { AccountBadge, accountName, keyModels, spentText, useDefaultAccount, usageOf } from './Accounts.tsx';
import { usePanelAbove } from './usePanelAbove.ts';

/** What the menu shows: a session's own settings, or those a new session will start with. */
export interface Tuning { model: string; effort?: Effort; ultracode?: boolean; fastMode?: boolean; fastModeBlocked?: string; permissionMode: PermissionMode }

/** The launcher's choice of a branch of its own for the new session (a folder in a git repository only). */
export interface Isolation { isolated: boolean; onChange: (isolated: boolean) => void }

/** The Claude account the session runs on (or the new one will), when there are two or more. */
export interface AccountChoice { id: string; onChange: (id: string) => void; started?: boolean }

/** Who the session runs on (or the new one will): Claude, or Codex or Gemini when installed; `started`: a switch, not a start. */
export interface ProviderChoice { value: WorkerCli | 'claude'; onChange: (value: WorkerCli | 'claude') => void; started?: boolean }

const NO_MODELS: readonly { id: string; name: string }[] = [];

export function TuneMenu({ tuning, cwd, onChange, compact = false, isolation, account, provider, title }: { tuning: Tuning; cwd: string; onChange: (change: TuneChange) => void; compact?: boolean; isolation?: Isolation; account?: AccountChoice; provider?: ProviderChoice; title?: string }) {
  const workerStatus = useSessions((s) => s.workerStatus);
  const preferences = useSessions((s) => s.preferences);
  const agents = WORKER_CLIS.filter((cli) => workerStatus[cli]);
  const catalog = useSessions((s) => s.models);
  const accounts = useSessions((s) => s.accounts);
  const sheeted = useMedia(SMALL_SCREEN);
  const who = provider?.value;
  const agent = who && who !== 'claude' ? who : null;
  const agentModels = useSessions((s) => (agent ? s.workerDetails[agent]?.models : undefined)) ?? NO_MODELS;
  const settingModel = useSessions((s) => (agent ? s.preferences[workerModelKey(agent)] : ''));
  const accountShown = account && providerCan(who, 'account') && accounts.length > 1 ? accounts.find((each) => each.id === account.id) : undefined;
  const api = account && !agent ? accounts.find((each) => each.id === account.id)?.api : undefined;
  const ownModels = api && !runsClaude(api) ? keyModels(api.models) : null;
  // Claude Code names ultracode in /effort's hint only when it is offered (dynamic workflows on, in its /config)
  const effortHint = useSessions((s) => (s.folderCommands[cwd] ?? s.commands).find((command) => command.name === 'effort')?.argumentHint);
  const ultracodeOffered = !!tuning.ultracode || effortHint === undefined || effortHint.includes('ultracode');
  const [open, setOpen] = useState(false);
  const [side, setSide] = useState<'account' | 'model' | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const close = useCallback(() => { setOpen(false); setSide(null); }, []);
  useDismiss(open, box, close);
  usePanelAbove(open && !sheeted, box, panel);
  const sheet = useRef<HTMLDivElement>(null);
  const accountRow = useRef<HTMLButtonElement>(null);
  const modelRow = useRef<HTMLButtonElement>(null);
  const sideBox = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const list = sideBox.current, row = (side === 'model' ? modelRow : accountRow).current, frame = panel.current;
    if (!side || sheeted || !list || !row || !frame) return;
    const place = () => {
      const gap = 8, screen = document.documentElement;
      const box = frame.getBoundingClientRect(), line = row.getBoundingClientRect();
      list.style.setProperty('--accounts-max', `${Math.max(160, screen.clientHeight - 2 * gap)}px`);
      const top = Math.max(gap, Math.min(line.top, screen.clientHeight - gap - list.offsetHeight));
      list.style.setProperty('--accounts-top', `${Math.round(top - box.top)}px`);
      list.dataset.side = box.right + gap + list.offsetWidth <= screen.clientWidth - gap ? 'right' : 'left';
    };
    place();
    const observer = new ResizeObserver(place);
    observer.observe(list);
    return () => observer.disconnect();
  }, [side, sheeted]);
  useLayoutEffect(() => { if (open && sheeted) sheet.current?.showPopover?.(); }, [open, sheeted]);
  const panelId = useId();
  const words = t.composer.tune;
  const agentChosen = tuning.model || settingModel;
  const chosen = agent ? agentChosen : tuning.model || 'default';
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
  const mode = words.modes[tuning.permissionMode].toLowerCase();
  const efforts = providerCan(who, 'effort'), fastModes = providerCan(who, 'fastMode'), ultracodes = providerCan(who, 'ultracode');
  const agentLabel = agent ? [providerName(agent, preferences), agentChosen && (agentModels.find((each) => each.id === agentChosen)?.name ?? agentChosen)].filter(Boolean).join(' · ') : '';
  const summary = [accountShown && accountName(accountShown), agent ? agentLabel : shortModelName(model), efforts && model.efforts.length > 0 && effortName(effort), mode, ultracodes && tuning.ultracode && words.ultracode, fastModes && tuning.fastMode && words.fast].filter(Boolean).join(' · ');
  // how far the slider is filled, and how hot it glows (data-effort)
  const fill = { '--fill': `${(steps.indexOf(effort) / Math.max(1, steps.length - 1)) * 100}%` } as CSSProperties;
  const allowed = (each: AccountInfo) => !account?.started || each.id === account.id || runsClaude(each.api) === runsClaude(api);
  const chooseAccount = (id: string) => { account?.onChange(id); setSide(null); };
  const back = sheeted ? () => setSide(null) : undefined;
  const sideList = side === 'account' && account && accounts.length > 1
    ? <AccountList box={sideBox} current={account.id} allowed={allowed} onChoose={chooseAccount} onBack={back} onAdd={close} />
    : side === 'model' && (!agent || agentModels.length > 0) ? (
      <div ref={sideBox} className="cp-tune__accounts cp-tune__models" role="radiogroup" aria-label={words.model}>
        {back && <button type="button" className="cp-tune__back" onClick={back}><BackIcon />{words.back}</button>}
        <div className="cp-tune__account-list">
          {options.map((choice) => (
            <button
              key={choice.value} type="button" role="radio" aria-checked={choice.value === chosen} className="cp-tune__model"
              onClick={() => { onChange({ model: choice.value === 'default' ? '' : choice.value }); setSide(null); }}
            >
              <span className="cp-tune__model-name">{shortModelName(choice)}</span>
              {modelHint(choice) && <span className="cp-tune__model-hint">{modelHint(choice)}</span>}
              {choice.value === chosen && <CheckIcon />}
            </button>
          ))}
        </div>
      </div>
    ) : null;

  const settings = (
    <div className="cp-tune__main">
      {sheeted && <p className="cp-tune__title">{title ?? words.sheetNew}</p>}
      {accountShown && (
        <section className="cp-tune__section">
          <p className="cp-tune__heading">{words.account}</p>
          <button ref={accountRow} type="button" className="cp-tune__account" aria-expanded={side === 'account'} onPointerEnter={(e) => { if (e.pointerType === 'mouse') setSide('account'); }} onClick={() => setSide(side === 'account' ? null : 'account')}>
            <AccountBadge account={accountShown} />
            <span className="cp-tune__account-name">{accountName(accountShown)}</span>
            <span className="cp-tune__account-usage">{shortUsage(accountShown)}</span>
            <ChevronRightIcon />
          </button>
        </section>
      )}
      {agent && agentModels.length === 0 && (
        <section className="cp-tune__section">
          <p className="cp-tune__heading">{words.model}</p>
          <label className="cp-tune__find">
            <input key={agentChosen} type="text" defaultValue={agentChosen} maxLength={100} placeholder={words.agentModelFree} aria-label={words.model} autoComplete="off" spellCheck={false} onBlur={(e) => { if (e.target.value.trim() !== agentChosen) onChange({ model: e.target.value.trim() }); }} onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); e.currentTarget.blur(); } }} />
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
        <label className="cp-tune__section cp-effort" style={fill}>
          <span className="cp-tune__heading">{words.effort} <output>{effortName(effort)}</output></span>
          <input type="range" min={0} max={steps.length - 1} step={1} value={steps.indexOf(effort)} onChange={(e) => onChange({ effort: steps[Number(e.target.value)] })} />
          <span className="cp-tune__steps" aria-hidden="true">{steps.map((step) => <span key={step || 'auto'} data-on={step === effort || undefined}>{stepName(step)}</span>)}</span>
        </label>
      )}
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
      {provider && agents.length > 0 && (
        <section className="cp-tune__section">
          <p className="cp-tune__heading" id={`${panelId}-provider`}>{words.provider}</p>
          <div className="cp-tune__modes cp-tune__agents" role="radiogroup" aria-labelledby={`${panelId}-provider`} title={provider.started ? words.providerSwitch : undefined}>
            {(['claude', ...agents] as const).map((each) => (
              <button
                key={each} type="button" role="radio" aria-checked={provider.value === each}
                disabled={each !== 'claude' && workerStatus[each] !== 'ready'}
                title={each !== 'claude' && workerStatus[each] !== 'ready' ? words.providerSignedOut(providerName(each, preferences)) : undefined}
                onClick={() => { if (provider.value !== each) provider.onChange(each); }}
              >
                {providerName(each, preferences)}
              </button>
            ))}
          </div>
        </section>
      )}
      <div className="cp-tune__switches">
        {isolation && (
          <label className="cp-tune__switch cp-tune__isolate">
            <span><BranchIcon /><strong>{t.branches.launcher.title}</strong></span>
            <input type="checkbox" role="switch" checked={isolation.isolated} aria-checked={isolation.isolated} onChange={(e) => isolation.onChange(e.target.checked)} />
          </label>
        )}
        {fastModes && fastOffered && (
          <label className="cp-tune__switch cp-fast">
            <span><FastIcon /><strong>{capitalized(words.fast)}</strong></span>
            <input type="checkbox" role="switch" checked={!!tuning.fastMode} aria-checked={!!tuning.fastMode} aria-describedby={tuning.fastMode && tuning.fastModeBlocked ? `${panelId}-fast` : undefined} onChange={(e) => onChange({ fastMode: e.target.checked })} />
          </label>
        )}
        {fastModes && tuning.fastMode && tuning.fastModeBlocked && <p className="cp-tune__note" id={`${panelId}-fast`}>{fastNote(tuning.fastModeBlocked)}</p>}
        {ultracodes && ultracodeOffered && (
          <label className="cp-tune__switch cp-ultracode">
            <span><UltracodeIcon /><strong>{words.ultracode}</strong></span>
            <input type="checkbox" role="switch" checked={!!tuning.ultracode} aria-checked={!!tuning.ultracode} onChange={(e) => onChange({ ultracode: e.target.checked })} />
          </label>
        )}
      </div>
    </div>
  );

  return (
    <div className="cp-tune" ref={box} data-effort={effort || 'auto'} data-ultracode={tuning.ultracode || undefined}>
      {compact ? (
        <Tooltip text={summary}>
          <button
            type="button" className="cp-icon-button cp-tune__chip" data-variant="outlined" aria-expanded={open} aria-controls={panelId}
            aria-label={`${words.title}: ${summary}`} onClick={() => (open ? close() : setOpen(true))}
          >{accountShown ? <AccountBadge account={accountShown} /> : <TuneIcon />}</button>
        </Tooltip>
      ) : (
        <button type="button" className="cp-button cp-tune__chip" aria-expanded={open} aria-controls={panelId} aria-label={summary} title={summary} onClick={() => (open ? close() : setOpen(true))}>
          {accountShown && <AccountBadge account={accountShown} />}
          {ultracodes && tuning.ultracode && <span className="cp-tune__ultracode"><UltracodeIcon /></span>}
          {fastModes && tuning.fastMode && <span className="cp-tune__fast"><FastIcon /></span>}
          <span className="cp-tune__summary">
            {agent ? agentLabel : shortModelName(model)}
            {efforts && model.efforts.length > 0 && effort && <span className="cp-muted"> · <span className="cp-tune__level">{effortName(effort)}</span></span>}
            <span className="cp-tune__mode"> · {mode}</span>
          </span>
          <ChevronDownIcon />
        </button>
      )}
      {open && !sheeted && (
        <div ref={panel} className="cp-tune__panel cp-popup" popover="manual" id={panelId} role="group" aria-label={words.title} data-accounts={sideList ? true : undefined}>
          {settings}
          {sideList}
        </div>
      )}
      {open && sheeted && (
        <div ref={sheet} className="cp-tune__overlay" popover="manual" onClick={(e) => { if (e.target === e.currentTarget) close(); }}>
          <div className="cp-tune__sheet" id={panelId} role="dialog" aria-label={title ?? words.sheetNew}>
            {sideList ?? settings}
          </div>
        </div>
      )}
    </div>
  );
}

function AccountList({ box, current, allowed, onChoose, onBack, onAdd }: { box: RefObject<HTMLDivElement | null>; current: string; allowed: (account: AccountInfo) => boolean; onChoose: (id: string) => void; onBack?: () => void; onAdd: () => void }) {
  const accounts = useSessions((s) => s.accounts);
  const chosen = useDefaultAccount();
  const [query, setQuery] = useState('');
  const words = t.composer.tune;
  const shown = useMemo(() => {
    const wanted = query.trim().toLowerCase();
    const sorted = [...accounts].sort((a, b) => Number(b.id === chosen) - Number(a.id === chosen));
    return wanted ? sorted.filter((each) => [accountName(each), each.email ?? '', each.plan ?? ''].some((text) => text.toLowerCase().includes(wanted))) : sorted;
  }, [accounts, chosen, query]);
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
        {shown.map((each) => {
          const usage = usageOf(each);
          const level = usage?.fiveHour ?? usage?.week ?? null;
          return (
            <button
              key={each.id} type="button" role="radio" aria-checked={each.id === current} className="cp-tune__account-row"
              disabled={!each.loggedIn || !allowed(each)} title={each.email ?? undefined} onClick={() => onChoose(each.id)}
            >
              <AccountBadge account={each} />
              <span className="cp-tune__account-name">{accountName(each)}{accountMoved(each) && <small>{t.common.accounts.movedShort}</small>}</span>
              {each.api ? <span className="cp-tune__account-usage">{spentText(each)}</span> : !each.loggedIn ? <span className="cp-tune__account-usage">{t.common.accounts.signedOut}</span> : (
                level === null ? <span className="cp-tune__account-usage">-</span> : (
                  <>
                    <progress className="cp-meter" data-level={usageLevel(level / 100)} value={level} max={100} />
                    <span className="cp-tune__account-usage">{t.common.percent(level)}</span>
                  </>
                )
              )}
            </button>
          );
        })}
        {!shown.length && <p className="cp-tune__empty">{words.noAccount}</p>}
      </div>
      <button type="button" className="cp-tune__add" onClick={add}><PlusIcon />{t.common.accounts.add}</button>
    </div>
  );
}

const shortUsage = (account: AccountInfo) => {
  if (account.api) return spentText(account);
  const usage = usageOf(account);
  if (!usage) return '';
  return usage.fiveHour !== null ? `5 h · ${t.common.percent(usage.fiveHour)}` : t.common.percent(usage.week ?? 0);
};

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

/** "Opus 5.5", and Open Space's short name for Claude Code's default: its own ("Default (recommended)") is long for a chip. */
const shortModelName = (choice: { value: string; label: string }) => (choice.value === 'default' ? t.session.models.default : choice.label.replace(/\s*\(.*\)$/, ''));
