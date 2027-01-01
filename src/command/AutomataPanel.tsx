import { type ReactNode, useMemo, useState } from 'react';
import type { AutomationTemplate } from '../../shared/automation-templates.ts';
import type { Trigger } from '../../shared/triggers.ts';
import { locale, t } from '../i18n/index.ts';
import { folderName, homeRelative } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { useSessions } from '../state/sessions.ts';
import { dayTones, scriptRunOf } from '../state/trigger-board.ts';
import { runsOf } from '../state/triggers.ts';
import { accountName } from './Accounts.tsx';
import { useRunsOn } from './AutomataDialog.tsx';
import { AutomataForm } from './AutomataForm.tsx';
import { busyOf, openSession, PanelShell, type PanelTab, RunList } from './AutomataParts.tsx';
import { MessageIcon, PauseIcon, StopIcon } from './Icons.tsx';
import { PanelPart } from './Place.tsx';
import { BrokenLinks } from './SecretPrompt.tsx';
import { useCan } from './useCan.ts';

const DAY_MS = 86_400_000;
const LATEST = 5;

/** The panel of the page: an automation there is, or a new one, from a template or not. */
export function AutomataPanel({ trigger, tab, from, onTab, onClose }: { trigger: Trigger | null; tab: PanelTab; from?: AutomationTemplate; onTab: (tab: PanelTab) => void; onClose: () => void }) {
  const changedAt = useSessions((s) => (trigger ? s.triggers.history[trigger.id]?.[0]?.at ?? 0 : 0));
  if (trigger && tab === 'overview') return <PanelShell trigger={trigger} tab={tab} onTab={onTab} onClose={onClose}><Overview trigger={trigger} /></PanelShell>;
  return <AutomataForm key={changedAt} trigger={trigger} tab={tab === 'advanced' ? tab : 'settings'} from={from} onTab={onTab} onClose={onClose} />;
}

function Overview({ trigger }: { trigger: Trigger }) {
  const state = useSessions((s) => s.triggers);
  const now = useNow(30_000);
  const [all, setAll] = useState(false);
  const words = t.automata.triggers, detail = t.automata.board.detail;
  const only = !!trigger.script?.only;
  const runs = runsOf(state.runs, trigger.id, Number.MAX_SAFE_INTEGER);
  const does = only ? trigger.script!.command || detail.scriptHidden : trigger.prompt;
  return (
    <>
      <State trigger={trigger} />
      <BrokenLinks triggerId={trigger.id} />
      {!all && <Days trigger={trigger} now={now} />}
      <PanelPart title={detail.runs} action={runs.length > LATEST && <button type="button" className="cp-button" data-variant="quiet" data-size="small" onClick={() => setAll(!all)}>{all ? detail.seeLess : detail.seeAll}</button>}>
        {runs.length ? <RunList runs={all ? runs : runs.slice(0, LATEST)} now={now} /> : <p className="cp-block cp-autos__none">{words.noRuns}</p>}
        {all && <p className="cp-autos__note">{words.busyRule(trigger.kind === 'webhook', only)}</p>}
      </PanelPart>
      {!all && <PanelPart title={detail.what}><p className="cp-autos__prompt" data-code={only || undefined}>{does}</p></PanelPart>}
      {!all && <PanelPart title={detail.settings}><Facts trigger={trigger} /></PanelPart>}
    </>
  );
}

/** What it is doing now, or why it does not start: nothing when it only waits for its time. */
function State({ trigger }: { trigger: Trigger }) {
  const state = useSessions((s) => s.triggers);
  const sessions = useSessions((s) => s.sessions);
  const paused = useSessions((s) => s.preferences.automataPaused);
  const { cancelTriggerRun, send } = useSessions.getState();
  const starts = useCan('runTrigger'), cancels = useCan('cancelTriggerRun');
  const words = t.automata.triggers, board = t.automata.board, detail = board.detail;
  const { working, busy } = busyOf(state.runs, sessions, trigger.id);
  const script = busy ? undefined : scriptRunOf(state.runs, trigger.id);
  const line = (said: string, actions?: ReactNode, tone?: 'work' | 'ask') => (
    <div className="cp-block cp-autos__state" data-live={tone} role="status">
      {tone ? <span className="cp-autos__live-dot" aria-hidden="true" /> : <PauseIcon />}<span>{said}</span>{actions}
    </div>
  );
  if (busy) {
    const asks = busy.state === 'perm';
    return line(asks ? words.asking(busy.name) : working.length > 1 ? words.workingMany(working.length) : words.working(busy.name), <>
      {starts && <button type="button" className="cp-icon-button" aria-label={words.stopHint(busy.name)} title={words.stopHint(busy.name)} disabled={busy.state === 'starting'} onClick={() => send({ t: 'interrupt', sessionId: busy.id })}><StopIcon /></button>}
      <button type="button" className="cp-button" onClick={() => openSession(busy.id)}><MessageIcon />{detail.open}</button>
    </>, asks ? 'ask' : 'work');
  }
  if (script) return line(detail.scriptWorking, cancels && <button type="button" className="cp-button" onClick={() => cancelTriggerRun(script.id)}><StopIcon />{words.stop}</button>, 'work');
  if (paused || !trigger.enabled) return line(paused ? board.allPausedShort : detail.pausedOne);
  return null;
}

function Days({ trigger, now }: { trigger: Trigger; now: number }) {
  const state = useSessions((s) => s.triggers);
  const sessions = useSessions((s) => s.sessions);
  const detail = t.automata.board.detail, legend = t.automata.board.day.legend;
  const tones = useMemo(() => dayTones(state.runs, trigger.id, sessions, now), [state.runs, trigger.id, sessions, now]);
  const first = now - (tones.length - 1) * DAY_MS;
  return (
    <PanelPart title={detail.days}>
      <div className="cp-autos__days">
        {tones.map((tone, index) => {
          const at = first + index * DAY_MS;
          const label = `${new Date(at).toLocaleDateString(locale(), { weekday: 'short', day: 'numeric', month: 'short' })}${tone ? ` · ${legend[tone === 'idle' ? 'planned' : tone]}` : ''}`;
          // biome-ignore lint/suspicious/noArrayIndexKey: fourteen fixed days
          return <i key={index} data-tone={tone ?? undefined} title={label} />;
        })}
      </div>
      <div className="cp-autos__days-ends"><span>{new Date(first).toLocaleDateString(locale(), { day: 'numeric', month: 'short' })}</span><span>{detail.today}</span></div>
    </PanelPart>
  );
}

function Facts({ trigger }: { trigger: Trigger }) {
  const state = useSessions((s) => s.triggers);
  const accounts = useSessions((s) => s.accounts);
  const preferences = useSessions((s) => s.preferences);
  const team = useSessions((s) => s.teams.teams.find((each) => each.id === trigger.team));
  const runsOn = useRunsOn(trigger);
  const words = t.automata.triggers, detail = t.automata.board.detail;
  const only = !!trigger.script?.only;
  const agentic = !trigger.team && !only;
  const account = accounts.find((each) => each.id === (trigger.account || preferences.automataAccount || preferences.defaultAccount || 'main'));
  // a script run alone has its own time limit, and no session to cap
  const limits = only ? [`${trigger.script!.minutes} min`] : [trigger.maxMinutes ? `${trigger.maxMinutes} min` : '', trigger.maxCost ? `${trigger.maxCost} $` : ''];
  const bots = state.messengers.filter((bot) => trigger.messengers.includes(bot.id)).map((bot) => bot.name);
  // what its bots are told: a script run alone is only reported when it goes wrong
  const told = trigger.notifyDone && !only ? `${detail.notifyIssue} ${detail.notifyDone}` : detail.notifyIssue;
  const folder = (only && trigger.script?.cwd) || trigger.cwd;
  let launches: ReactNode = <>{detail.session(runsOn)}{trigger.effort && <span className="cp-autos__mono"> · {trigger.effort}</span>}</>;
  if (only) launches = detail.aScript;
  else if (trigger.team) launches = team?.name ?? words.errors.team;
  return (
    <dl className="cp-block cp-autos__facts">
      <div><dt>{detail.launches}</dt><dd>{launches}</dd></div>
      {trigger.script && !only && <div><dt>{detail.condition}</dt><dd className="cp-autos__mono" title={trigger.script.command}>{trigger.script.command || detail.scriptHidden}</dd></div>}
      {accounts.length > 1 && !only && !trigger.provider && <div><dt>{t.common.accounts.session}</dt><dd>{account ? accountName(account) : words.fields.accountDefault}</dd></div>}
      {!trigger.team && <div><dt>{detail.folder}</dt><dd className="cp-autos__mono">{homeRelative(folder) || folderName(folder)}</dd></div>}
      {trigger.role && !only && <div><dt>{detail.role}</dt><dd>{trigger.role}</dd></div>}
      <div><dt>{detail.cap}</dt><dd>{limits.filter(Boolean).join(' · ') || detail.noCap}</dd></div>
      <div><dt>{detail.notify}</dt><dd>{bots.length ? `${bots.join(', ')}, ${told}` : detail.notifyNone}</dd></div>
      {agentic && <div><dt>{detail.tools}</dt><dd title={trigger.allowedTools.join('\n') || undefined}>{detail.toolsCount(trigger.allowedTools.length)}</dd></div>}
    </dl>
  );
}
