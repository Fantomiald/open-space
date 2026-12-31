import type { Quota, QuotaWindow, WorkerCli, WorkerLimit } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { agentsInUse, agentsWithLimits, agentTitle, limitWindowName, limitWindowShort, liveLimits, shortestLimit } from '../state/agent-usage.ts';
import { liveQuota, quotaWindowName, resetLabel, usageLevel } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { agentName } from '../state/agent-name.ts';

const LONGER_SHOWN_FROM = 0.8;
const percent = (utilization: number) => Math.min(100, Math.max(0, Math.round(utilization * 100)));

const windowsOf = (reported: Quota | null, now: number): QuotaWindow[] => {
  const quota = reported ? liveQuota(reported, now) : null;
  if (!quota) return [];
  return quota.windows.length || quota.fiveHour === null ? quota.windows : [{ name: 'five_hour', utilization: quota.fiveHour, resetsAt: quota.resetsAt }];
};

/** The agents the sessions run on, as one stable string: the meter only renders again when that set changes. */
const selectProviders = (state: { sessions: Record<string, { provider?: WorkerCli }> }): string => [...new Set(Object.values(state.sessions).flatMap((session) => (session.provider ? [session.provider] : [])))].sort().join(',');

/**
 * The usage in the header, as rings that fill up: the five hours when the plan has them, then the fullest longer window
 * (the week); hovering or focusing them shows every usage window and when each frees up. Without `quota` (two accounts or
 * more: Claude's ring is on the account's badge), only the agents' rings, and nothing when none is in use.
 */
export function QuotaMeter({ quota: reported }: { quota: Quota | null }) {
  const now = useNow(60_000);
  const workerDetails = useSessions((s) => s.workerDetails);
  const providers = useSessions(selectProviders);
  const preferences = useSessions((s) => s.preferences);
  const windows = windowsOf(reported, now);
  const five = windows.find((window) => window.name === 'five_hour');
  const longer = windows.filter((window) => window.name !== 'five_hour').reduce<(typeof windows)[number] | null>((most, window) => (!most || window.utilization > most.utilization ? window : most), null);
  const agents = agentsWithLimits(workerDetails).map((cli) => ({ cli, title: agentTitle(cli, workerDetails[cli], preferences), limits: liveLimits(workerDetails[cli]?.limits ?? [], now) }));
  const rings = agentsInUse(workerDetails, providers ? providers.split(',').map((provider) => ({ provider: provider as WorkerCli })) : [], preferences).flatMap((cli) => {
    const shortest = shortestLimit(agents.find((agent) => agent.cli === cli)?.limits ?? []);
    return shortest ? [{ cli, limit: shortest }] : [];
  });
  if (!windows.length && (reported === null ? !rings.length : !agents.length)) return null;
  const at = new Date(now);
  const words = t.common.quota;
  return (
    <div className="cp-quota">
      {/* Escape closes the details here: going further, it would close or interrupt the open session (App.tsx) */}
      <button
        type="button" className="cp-quota__trigger" aria-describedby="quota-details"
        onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); e.currentTarget.blur(); } }}
      >
        {five && <><Ring name={five.name} utilization={five.utilization} /><QuotaLabel window={five} /></>}
        {longer && (!five || longer.utilization >= LONGER_SHOWN_FROM) && <><Ring name={longer.name} utilization={longer.utilization} /><QuotaLabel window={longer} /></>}
        {rings.map(({ cli, limit }) => <AgentRing key={cli} cli={cli} limit={limit} name={agentName(cli, preferences)} />)}
      </button>
      <div className="cp-quota__details" id="quota-details" role="tooltip">
        {windows.length > 0 && (
          <>
            <p className="cp-quota__heading">{words.heading}</p>
            <Windows windows={windows} now={at} />
            <p className="cp-quota__note">{words.note}</p>
          </>
        )}
        {agents.map((agent) => (
          <section key={agent.cli} className="cp-quota__agent">
            <p className="cp-quota__heading">{agent.title}</p>
            <ul className="cp-quota__windows">
              {agent.limits.map((limit) => (
                <li key={limit.windowMinutes}>
                  <UsageRow name={limitWindowName(limit.windowMinutes)} utilization={limit.percent / 100} resetsAt={limit.resetsAt} now={at} />
                </li>
              ))}
            </ul>
          </section>
        ))}
      </div>
    </div>
  );
}

const Windows = ({ windows, now }: { windows: readonly QuotaWindow[]; now: Date }) => (
  <ul className="cp-quota__windows">
    {windows.map((window) => <li key={window.name}><UsageRow name={quotaWindowName(window.name)} utilization={window.utilization} resetsAt={window.resetsAt} now={now} /></li>)}
  </ul>
);

/** A window of the details: its name, its percentage, a meter, and when it resets; Claude's and an agent's alike. */
function UsageRow({ name, utilization, resetsAt, now }: { name: string; utilization: number; resetsAt: number | null; now: Date }) {
  const words = t.common.quota;
  return (
    <>
      <span className="cp-quota__name">{name}</span>
      <span className="cp-quota__percent">{t.common.percent(percent(utilization))}</span>
      <progress className="cp-meter" data-level={usageLevel(utilization)} value={percent(utilization)} max={100} />
      <span className="cp-quota__reset">{resetsAt ? words.resetsAt(resetLabel(resetsAt, now)) : words.resetUnknown}</span>
    </>
  );
}

/** An agent's shortest window in the trigger, its name in the label: a ring of the same family as Claude's. */
function AgentRing({ cli, limit, name }: { cli: WorkerCli; limit: WorkerLimit; name: string }) {
  const utilization = limit.percent / 100;
  return (
    <>
      <Ring name={limitWindowName(limit.windowMinutes)} utilization={utilization} agent={cli} title={`${name}, ${limitWindowName(limit.windowMinutes)}`} />
      <span className="cp-quota__label" data-agent={cli} aria-hidden="true">{t.focus.quotaLabel(`${name} ${limitWindowShort(limit.windowMinutes)}`, percent(utilization))}</span>
    </>
  );
}

function QuotaLabel({ window }: { window: QuotaWindow }) {
  return <span className="cp-quota__label" aria-hidden="true">{t.focus.quotaLabel(t.focus.quotaShort[window.name] ?? quotaWindowName(window.name), percent(window.utilization))}</span>;
}

/** One usage window as a ring, its percentage in the middle (its name for screen readers and on hover). */
export function Ring({ name, utilization, agent, title }: { name: string; utilization: number; agent?: WorkerCli; title?: string }) {
  const label = title ?? quotaWindowName(name);
  return (
    <span className="cp-quota__ring" data-level={usageLevel(utilization)} data-agent={agent} title={label}>
      <span className="cp-sr-only">{label}</span>
      <svg viewBox="0 0 36 36" aria-hidden="true">
        <circle cx="18" cy="18" r="15.5" pathLength={100} />
        <circle cx="18" cy="18" r="15.5" pathLength={100} strokeDasharray={`${percent(utilization)} 100`} />
      </svg>
      <span className="cp-quota__value">{percent(utilization)}<span className="cp-sr-only"> %</span></span>
    </span>
  );
}
