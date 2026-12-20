import type { MouseEvent } from 'react';
import type { SessionInfo } from '../../shared/protocol.ts';
import type { TeamRun } from '../../shared/teams.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { ChevronLeftIcon, PlayIcon, StopIcon } from './Icons.tsx';
import { useCan } from './useCan.ts';
import { Tooltip } from '../design/Tooltip.tsx';

export function HaltButton({ run, iconOnly = false }: { run: TeamRun; iconOnly?: boolean }) {
  const halts = useCan('haltTeamRun');
  const { haltTeamRun, continueTeamRun } = useSessions.getState();
  if (run.ended || !halts) return null;
  const words = t.teams.run;
  const label = run.halted ? words.continue : words.stop;
  const hint = run.halted ? label : words.stopHint;
  const act = (event: MouseEvent) => { event.stopPropagation(); if (run.halted) continueTeamRun(run.id); else haltTeamRun(run.id); };
  if (iconOnly) return <Tooltip text={hint}><button type="button" className="cp-icon-button" data-tone={run.halted ? undefined : 'danger'} aria-label={label} onClick={act}>{run.halted ? <PlayIcon /> : <StopIcon />}</button></Tooltip>;
  return (
    <button type="button" className="cp-button cp-halt" data-size="small" aria-label={label} data-variant={run.halted ? 'primary' : undefined} data-tone={run.halted ? undefined : 'danger'} title={run.halted ? undefined : hint} onClick={act}>
      {run.halted ? <PlayIcon /> : <StopIcon />}<span className="cp-halt__label">{label}</span>
    </button>
  );
}

export function TeamBar({ session }: { session: SessionInfo }) {
  const run = useSessions((s) => s.teams.runs.find((each) => each.id === session.team?.runId));
  const { teamTab } = useSessions.getState();
  if (!session.team || !run) return null;
  const lead = run.leadSessionId ?? session.id;
  const name = run.teamName || session.team.name;
  return (
    <nav className="cp-teambar" aria-label={name} data-halted={run.halted || undefined}>
      <button type="button" className="cp-teambar__back" onClick={() => teamTab(run.id, session.id, null, lead)}>
        <ChevronLeftIcon /><span>{t.teams.bar.back(name)}</span>
      </button>
      <span className="cp-teambar__note">{run.halted ? t.teams.states.halted : t.teams.bar.private}</span>
      <HaltButton run={run} />
    </nav>
  );
}
