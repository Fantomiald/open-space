import { type ReactNode, useState } from 'react';
import type { SessionInfo } from '../../shared/protocol.ts';
import { hookUrl, inputOf, type Trigger, type TriggerRun } from '../../shared/triggers.ts';
import { locale, t } from '../i18n/index.ts';
import { capitalized, folderName, formatClock, formatDuration } from '../lib/format.ts';
import { displayName, isWorking } from '../state/queue.ts';
import { useSessions } from '../state/sessions.ts';
import { askSure } from '../state/sure.ts';
import { folderOf, scriptRunOf, toneOf, type RunTone } from '../state/trigger-board.ts';
import { runAction, runsOf, runStatus } from '../state/triggers.ts';
import { dayLabel, scheduleLabel, TriggerFace } from './AutomataDialog.tsx';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { Fibre } from './Fibre.tsx';
import { AlertIcon, ClockIcon, CopyIcon, FailedIcon, MessageIcon, MoreIcon, PlayIcon, QuestionIcon, ReadyIcon, RemoveIcon, StartingIcon, StopIcon, TerminalIcon, TestIcon } from './Icons.tsx';
import { MenuItems } from './MenuItems.tsx';
import { PanelHead, PanelTitle } from './Place.tsx';
import { ScriptResult } from './ScriptFields.tsx';
import { Switch } from './Switch.tsx';
import { useCan } from './useCan.ts';

const DAY_MS = 86_400_000;

function shortDate(at: number, now: number): string {
  const startOf = (time: number) => new Date(time).setHours(0, 0, 0, 0);
  const days = Math.round((startOf(now) - startOf(at)) / DAY_MS);
  if (days === 0) return formatClock(at);
  if (days === 1) return dayLabel(at, now);
  return `${new Date(at).toLocaleDateString(locale(), { day: '2-digit', month: '2-digit' })} ${formatClock(at)}`;
}

/** When it starts next: "in 3 h", then the day once it is more than a day away. */
export const upcoming = (next: number, now: number) => (next - now < DAY_MS ? t.automata.board.in(formatDuration(next - now)) : dayLabel(next, now).replace(` ${formatClock(next)}`, ''));

export function busyOf(runs: readonly TriggerRun[], sessions: Record<string, SessionInfo>, triggerId: string) {
  const working = runsOf(runs, triggerId, Number.MAX_SAFE_INTEGER).flatMap((run) => {
    const session = run.outcome === 'started' ? sessions[run.sessionId ?? ''] : undefined;
    return session && (isWorking(session) || session.state === 'perm') ? [session] : [];
  });
  return { working, busy: working.find((session) => session.state === 'perm') ?? working[0] ?? null };
}

export function ToneIcon({ tone }: { tone: RunTone }) {
  if (tone === 'ok') return <ReadyIcon />;
  if (tone === 'capped') return <AlertIcon />;
  if (tone === 'bad') return <FailedIcon />;
  if (tone === 'ask') return <QuestionIcon />;
  if (tone === 'live') return <StartingIcon />;
  return <ClockIcon />;
}

export const openSession = (id: string) => { const { openAutomata, show } = useSessions.getState(); openAutomata(false); show(id); };

/** The views of the page, or the parts of its panel. */
export function PageTabs<Key extends string>({ label, value, items, onChange }: { label: string; value: Key; items: readonly { key: Key; label: ReactNode }[]; onChange: (key: Key) => void }) {
  return (
    <div className="cp-autos__tabs" role="tablist" aria-label={label}>
      {items.map((item) => <button key={item.key} type="button" role="tab" aria-selected={value === item.key} onClick={() => onChange(item.key)}>{item.label}</button>)}
    </div>
  );
}

export type PanelTab = 'overview' | 'settings' | 'advanced';

/** The panel of an automation, or of a new one: its name, what is done with it, and its parts. `note`: where its saving stands. */
export function PanelShell({ trigger, tab, note, making, onTab, onClose, children }: { trigger: Trigger | null; tab: PanelTab; note?: ReactNode; making?: ReactNode; onTab: (tab: PanelTab) => void; onClose: () => void; children: ReactNode }) {
  const manages = useCan('saveTrigger');
  const words = t.automata.board;
  const names = words.detail.tabs;
  const tabs: PanelTab[] = trigger ? (manages ? ['overview', 'settings', 'advanced'] : ['overview']) : ['settings', 'advanced'];
  return (
    <>
      <PanelHead onClose={onClose}>{note}{trigger ? <Actions trigger={trigger} manages={manages} onTest={() => { onTab('settings'); setTimeout(() => document.getElementById('setting-trigger-test-body')?.scrollIntoView({ behavior: 'smooth', block: 'center' }), 60); }} /> : making}</PanelHead>
      <PanelTitle mark={trigger && <PanelMark trigger={trigger} />} name={trigger ? trigger.name || words.editor.untitled : words.add} note={trigger ? <PanelNote trigger={trigger} /> : words.newIntro} />
      {tabs.length > 1 && <PageTabs label={trigger?.name ?? words.add} value={tab} items={tabs.map((key) => ({ key, label: names[key] }))} onChange={onTab} />}
      <div className="cp-slide__body" key={tab}>{children}</div>
    </>
  );
}

const useLive = (trigger: Trigger) => {
  const runs = useSessions((s) => s.triggers.runs), sessions = useSessions((s) => s.sessions);
  const { busy } = busyOf(runs, sessions, trigger.id);
  return { busy, script: busy ? undefined : scriptRunOf(runs, trigger.id) };
};

/** Where it works, and when it starts. */
function PanelNote({ trigger }: { trigger: Trigger }) {
  const teams = useSessions((s) => s.teams.teams);
  return [folderName(folderOf(trigger, teams)), scheduleLabel(trigger).replace(/^./, (first) => first.toLowerCase())].filter(Boolean).join(', ');
}

function PanelMark({ trigger }: { trigger: Trigger }) {
  const { busy, script } = useLive(trigger);
  const live = busy?.state === 'perm' ? 'ask' : busy || script ? 'work' : undefined;
  return <span className="cp-autos__tile" data-live={live}><TriggerFace trigger={trigger} />{live && <Fibre />}</span>;
}

/** What is done with an automation, whole: on or off, started now, and the rest in a menu. */
function Actions({ trigger, manages, onTest }: { trigger: Trigger; manages: boolean; onTest: () => void }) {
  const { busy, script } = useLive(trigger);
  const { menu, close, openAt } = useContextMenu<string>();
  const starts = useCan('runTrigger');
  const base = useSessions((s) => (s.preferences.hooksAddress ? `${s.preferences.hooksAddress}/hooks` : s.triggers.hookBase));
  const { saveTrigger, runTrigger, deleteTrigger } = useSessions.getState();
  const words = t.automata.triggers, board = t.automata.board;
  const hook = trigger.kind === 'webhook';
  return (
    <>
      {manages && <Switch checked={trigger.enabled} label={trigger.enabled ? words.pause : words.resume} onChange={() => saveTrigger(trigger.id, { ...inputOf(trigger), enabled: !trigger.enabled })} />}
      {(manages || hook) && <button type="button" className="cp-icon-button" aria-label={board.more} title={board.more} aria-haspopup="menu" onClick={(event) => openAt('more', event)}><MoreIcon /></button>}
      {starts && <button type="button" className="cp-button" data-variant={busy || script ? undefined : 'primary'} disabled={!!busy || !!script} onClick={() => runTrigger(trigger.id)}><PlayIcon />{board.detail.run}</button>}
      {menu && (
        <ContextMenu key={menu.id} menu={menu} label={board.more} onClose={close}>
          <MenuItems close={close} items={[
            ...(hook ? [{ label: board.detail.copyHook, icon: <CopyIcon />, run: () => void navigator.clipboard.writeText(hookUrl(base, trigger)) }] : []),
            ...(hook && manages && !trigger.team && !trigger.script?.only ? [{ label: words.test, icon: <TestIcon />, run: onTest }] : []),
            ...(manages ? [{ label: words.remove, icon: <RemoveIcon />, danger: true, run: () => askSure({ title: t.common.sure.delete(trigger.name), said: t.common.sure.automation, yes: t.common.sure.deleteYes, act: () => deleteTrigger(trigger.id) }) }] : []),
          ]} />
        </ContextMenu>
      )}
    </>
  );
}

/** A list of runs; `data-bare` when no row has a button, so the rows drop the column kept for one. */
export function RunList({ runs, now, names, onPick }: { runs: readonly TriggerRun[]; now: number; names?: ReadonlyMap<string, string>; onPick?: (triggerId: string) => void }) {
  const sessions = useSessions((s) => s.sessions);
  const cancels = useCan('cancelTriggerRun');
  const bare = !runs.some((run) => runAction(run, run.sessionId ? sessions[run.sessionId] : undefined, cancels));
  return (
    <ul className="cp-block cp-autos__runs" data-named={names ? true : undefined} data-bare={bare || undefined}>
      {runs.map((run) => <RunRow key={run.id} run={run} now={now} {...(names ? { name: names.get(run.triggerId) ?? run.triggerId, onName: () => onPick?.(run.triggerId) } : {})} />)}
    </ul>
  );
}

function RunRow({ run, now, name, onName }: { run: TriggerRun; now: number; name?: string; onName?: () => void }) {
  const when = name === undefined ? shortDate(run.at, now) : formatClock(run.at);
  const sessions = useSessions((s) => s.sessions);
  const { cancelTriggerRun } = useSessions.getState();
  const cancels = useCan('cancelTriggerRun');
  const words = t.automata.triggers;
  const session = run.sessionId ? sessions[run.sessionId] : undefined;
  const status = runStatus(run, session);
  const tone = toneOf(status);
  const detail = t.automata.board.detail;
  const [opened, setOpened] = useState(false);
  // what a script run found nothing to do says is in its words already
  const error = status === 'nothing' ? undefined : run.error;
  const times = status === 'nothing' && run.times! > 1 ? ` × ${run.times}` : '';
  const toggle = opened ? detail.hideOutput : detail.showOutput;
  const kind = runAction(run, session, cancels);
  let action = <span />;
  if (kind === 'cancelQueued') action = <button type="button" className="cp-button" data-size="small" onClick={() => cancelTriggerRun(run.id)}>{words.cancelQueued}</button>;
  else if (kind === 'stop') action = <button type="button" className="cp-icon-button" aria-label={words.stop} title={words.stop} onClick={() => cancelTriggerRun(run.id)}><StopIcon /></button>;
  else if (session && kind === 'open') action = <button type="button" className="cp-icon-button" aria-label={`${displayName(session)} · ${words.openSession}`} title={`${displayName(session)} · ${words.openSession}`} onClick={() => openSession(session.id)}><MessageIcon /></button>;
  else if (kind === 'output') action = <button type="button" className="cp-icon-button" aria-label={toggle} title={toggle} aria-expanded={opened} onClick={() => setOpened(!opened)}><TerminalIcon /></button>;
  return (
    <li className="cp-autos__run" data-tone={tone}>
      <ToneIcon tone={tone} />
      {name !== undefined && <button type="button" className="cp-autos__run-name" onClick={onName}>{name}</button>}
      <span className="cp-autos__run-text" title={error ?? (status === 'seat' ? words.seatWhy : undefined)}>
        {capitalized(words.outcome[status])}{times}{status === 'seat' && run.places ? ` (${run.places}/${run.places})` : ''} <span>· {words.source[run.source]}{error ? ` · ${error}` : ''}</span>
      </span>
      <span className="cp-autos__run-when">{when}</span>
      {action}
      {opened && run.script && <div className="cp-autos__run-output"><ScriptResult outcome={run.script} /></div>}
    </li>
  );
}
