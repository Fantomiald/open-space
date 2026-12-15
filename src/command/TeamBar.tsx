import type { SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { ChevronLeftIcon } from './Icons.tsx';

export function TeamBar({ session }: { session: SessionInfo }) {
  const run = useSessions((s) => s.teams.runs.find((each) => each.id === session.team?.runId));
  const { teamTab } = useSessions.getState();
  if (!session.team || !run) return null;
  const lead = run.leadSessionId ?? session.id;
  const name = run.teamName || session.team.name;
  return (
    <nav className="cp-teambar" aria-label={name}>
      <button type="button" className="cp-teambar__back" onClick={() => teamTab(run.id, session.id, null, lead)}>
        <ChevronLeftIcon /><span>{t.teams.bar.back(name)}</span>
      </button>
      <span className="cp-teambar__note">{t.teams.bar.private}</span>
    </nav>
  );
}
