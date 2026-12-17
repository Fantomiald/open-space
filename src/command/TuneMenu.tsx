import { type CSSProperties, useCallback, useId, useRef, useState } from 'react';
import { runsClaude } from '../../shared/api-accounts.ts';
import { EFFORTS, PERMISSION_MODES, PROVIDER_NAMES, WORKER_CLIS, type Effort, type PermissionMode, type TuneChange, type WorkerCli } from '../../shared/protocol.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { modeLabel, models } from '../state/labels.ts';
import { useSessions } from '../state/sessions.ts';
import { BranchIcon, FastIcon, TuneIcon, UltracodeIcon } from './Icons.tsx';
import { useDismiss } from './useDismiss.ts';
import { AccountBadge, AccountMenu, accountName, keyModels } from './Accounts.tsx';
import { usePanelAbove } from './usePanelAbove.ts';

/** What the menu shows: a session's own settings, or those a new session will start with. */
export interface Tuning { model: string; effort?: Effort; ultracode?: boolean; fastMode?: boolean; fastModeBlocked?: string; permissionMode: PermissionMode }

/**
 * The model, effort, permissions, ultracode and fast mode in one button (the bar has no room for five more), opening a panel to
 * change them at once: a running session's (see Session.tune), or the next one's in the launcher. The models are Claude
 * Code's own list, with the efforts each takes and whether it takes fast mode; until it was asked for, Open Space's short
 * list, every effort and fast mode offered.
 * In a small window, the button is an icon that says them in its tooltip.
 */
/** The launcher's choice of a branch of its own for the new session (a folder in a git repository only). */
export interface Isolation { isolated: boolean; onChange: (isolated: boolean) => void }

/** The Claude account the session runs on (or the new one will), when there are two or more. */
export interface AccountChoice { id: string; onChange: (id: string) => void; started?: boolean }

/** Who the session runs on (or the new one will): Claude, or Codex or Gemini when installed; `started`: a switch, not a start. */
export interface ProviderChoice { value: WorkerCli | 'claude'; onChange: (value: WorkerCli | 'claude') => void; started?: boolean }

export function TuneMenu({ tuning, cwd, onChange, compact = false, isolation, account, provider }: { tuning: Tuning; cwd: string; onChange: (change: TuneChange) => void; compact?: boolean; isolation?: Isolation; account?: AccountChoice; provider?: ProviderChoice }) {
  const workerStatus = useSessions((s) => s.workerStatus);
  const agents = WORKER_CLIS.filter((cli) => workerStatus[cli]);
  const catalog = useSessions((s) => s.models);
  const accounts = useSessions((s) => s.accounts);
  const accountShown = account && accounts.length > 1 ? accounts.find((each) => each.id === account.id) : undefined;
  const api = account ? accounts.find((each) => each.id === account.id)?.api : undefined;
  const ownModels = api && !runsClaude(api) ? keyModels(api.models) : null;
  // Claude Code names ultracode in /effort's hint only when it is offered (dynamic workflows on, in its /config)
  const effortHint = useSessions((s) => (s.folderCommands[cwd] ?? s.commands).find((command) => command.name === 'effort')?.argumentHint);
  const ultracodeOffered = !!tuning.ultracode || effortHint === undefined || effortHint.includes('ultracode');
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  usePanelAbove(open, box, panel);
  const panelId = useId();
  const words = t.composer.tune;
  const chosen = tuning.model || 'default';
  const choices: { value: string; label: string; description?: string; efforts: readonly Effort[]; fast?: boolean }[] = ownModels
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
  const onAgent = !!provider && provider.value !== 'claude';
  const summary = [onAgent ? PROVIDER_NAMES[provider.value] : shortModelName(model), !onAgent && model.efforts.length > 0 && effortName(effort), modeLabel(tuning.permissionMode, 'short'), tuning.ultracode && words.ultracode, tuning.fastMode && words.fast, accountShown && accountName(accountShown)].filter(Boolean).join(' · ');
  // how far the slider is filled, and how hot it glows (data-effort)
  const fill = { '--fill': `${(steps.indexOf(effort) / Math.max(1, steps.length - 1)) * 100}%` } as CSSProperties;
  return (
    <div className="cp-tune" ref={box} data-effort={effort || 'auto'} data-ultracode={tuning.ultracode || undefined}>
      {compact ? (
        <Tooltip text={summary}>
          <button
            type="button" className="cp-icon-button cp-tune__chip" data-variant="outlined" aria-expanded={open} aria-controls={panelId}
            aria-label={`${words.title} : ${summary}`} onClick={() => setOpen(!open)}
          >{accountShown ? <AccountBadge account={accountShown} /> : <TuneIcon />}</button>
        </Tooltip>
      ) : (
        <button type="button" className="cp-button cp-tune__chip" aria-expanded={open} aria-controls={panelId} aria-label={summary} title={summary} onClick={() => setOpen(!open)}>
          {tuning.ultracode && <span className="cp-tune__ultracode"><UltracodeIcon /></span>}
          {tuning.fastMode && <span className="cp-tune__fast"><FastIcon /></span>}
          {accountShown && <AccountBadge account={accountShown} />}
          <span className="cp-tune__summary">{onAgent ? PROVIDER_NAMES[provider.value] : shortModelName(model)}{!onAgent && model.efforts.length > 0 && <span className="cp-muted"> · <span className="cp-tune__level">{effortName(effort)}</span></span>}</span>
        </button>
      )}
      {open && (
        <div ref={panel} className="cp-tune__panel cp-popup" popover="manual" id={panelId} role="group" aria-label={words.title}>
          {!onAgent && (
            <label className="cp-popover-field">
              <span>{words.model}</span>
              <select value={chosen} onChange={(e) => onChange({ model: e.target.value === 'default' ? '' : e.target.value })}>
                {options.map((choice) => <option key={choice.value} value={choice.value}>{shortModelName(choice)}</option>)}
              </select>
            </label>
          )}
          {!onAgent && steps.length > 1 && (
            <label className="cp-popover-field cp-effort" style={fill}>
              <span>{words.effort} <output>{effortName(effort)}</output></span>
              <input type="range" min={0} max={steps.length - 1} step={1} value={steps.indexOf(effort)} onChange={(e) => onChange({ effort: steps[Number(e.target.value)] })} />
            </label>
          )}
          <label className="cp-popover-field">
            <span>{words.permissions}</span>
            <select value={tuning.permissionMode} title={modeLabel(tuning.permissionMode)} onChange={(e) => onChange({ permissionMode: e.target.value as PermissionMode })}>
              {PERMISSION_MODES.map((mode) => <option key={mode} value={mode}>{modeLabel(mode, 'short')}</option>)}
            </select>
          </label>
          {provider && agents.length > 0 && (
            <div className="cp-popover-field">
              <span id={`${panelId}-provider`}>{words.provider}</span>
              <div className="cp-segmented cp-tune__folder" role="group" aria-labelledby={`${panelId}-provider`} title={provider.started ? words.providerSwitch : undefined}>
                {(['claude', ...agents] as const).map((each) => (
                  <button
                    key={each} type="button" aria-pressed={provider.value === each}
                    disabled={each !== 'claude' && workerStatus[each] !== 'ready'}
                    title={each !== 'claude' && workerStatus[each] !== 'ready' ? words.providerSignedOut(PROVIDER_NAMES[each]) : undefined}
                    onClick={() => { if (provider.value !== each) provider.onChange(each); }}
                  >
                    {PROVIDER_NAMES[each]}
                  </button>
                ))}
              </div>
            </div>
          )}
          {account && accounts.length > 1 && (
            <div className="cp-popover-field">
              <span>{t.common.accounts.session}</span>
              <AccountMenu
                field value={account.id} heading={t.common.accounts.session} label={(name) => `${t.common.accounts.session}: ${name}`} onChange={account.onChange}
                allowed={(each) => !account.started || each.id === account.id || runsClaude(each.api) === runsClaude(api)}
              />
            </div>
          )}
          {isolation && (
            <div className="cp-popover-field">
              <span id={`${panelId}-folder`}>{t.branches.tune.folder}</span>
              <div className="cp-segmented cp-tune__folder" role="group" aria-labelledby={`${panelId}-folder`}>
                <button type="button" aria-pressed={!isolation.isolated} title={t.branches.tune.sharedTitle} onClick={() => isolation.onChange(false)}>{t.branches.tune.shared}</button>
                <button type="button" aria-pressed={isolation.isolated} title={t.branches.tune.isolatedTitle} onClick={() => isolation.onChange(true)}><BranchIcon />{t.branches.tune.isolated}</button>
              </div>
            </div>
          )}
          {!onAgent && ultracodeOffered && (
            <label className="cp-tune__switch cp-ultracode">
              <span><UltracodeIcon /><strong>{words.ultracode}</strong></span>
              <input type="checkbox" role="switch" checked={!!tuning.ultracode} aria-checked={!!tuning.ultracode} onChange={(e) => onChange({ ultracode: e.target.checked })} />
            </label>
          )}
          {!onAgent && fastOffered && (
            <label className="cp-tune__switch cp-fast">
              <span><FastIcon /><strong>{words.fast}</strong></span>
              <input type="checkbox" role="switch" checked={!!tuning.fastMode} aria-checked={!!tuning.fastMode} aria-describedby={tuning.fastMode && tuning.fastModeBlocked ? `${panelId}-fast` : undefined} onChange={(e) => onChange({ fastMode: e.target.checked })} />
            </label>
          )}
          {tuning.fastMode && tuning.fastModeBlocked && <p className="cp-tune__note" id={`${panelId}-fast`}>{fastNote(tuning.fastModeBlocked)}</p>}
        </div>
      )}
    </div>
  );
}

/** Why Claude Code does not serve fast mode (Session.onFastMode), as it says it; a reason it adds later reads as "not for now". */
const fastNote = (blocked: string) => {
  const notes: Record<string, string> = t.composer.tune.fastBlocked;
  return notes[blocked] ?? t.composer.tune.fastBlocked.unknown;
};

/** "Opus 5.5", and Open Space's short name for Claude Code's default: its own ("Default (recommended)") is long for a chip. */
const shortModelName = (choice: { value: string; label: string }) => (choice.value === 'default' ? t.session.models.default : choice.label.replace(/\s*\(.*\)$/, ''));
