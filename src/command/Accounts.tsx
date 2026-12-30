// The Claude accounts: the header's switch of the account new sessions start on, and Settings > Accounts, where they
// are added (signed in in the browser), made the default, signed in again or removed (server/common/src/settings/accounts.rs).
import { Fragment, useCallback, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { agentClis, agentOn, type WorkerCli } from '../../shared/protocol.ts';
import { ACCOUNT_COLORS } from '../../shared/account-colors.ts';
import { isFreeApi, MODEL_ALIASES, type ApiModels } from '../../shared/api-accounts.ts';
import { accountMoved, MAIN_ACCOUNT, needsSignIn, type AccountInfo, type Quota, type QuotaWindow, type WorkerDetails, type WorkerLimit } from '../../shared/protocol.ts';
import { accountRelay, isWorkerCli, tellsUsage } from '../../shared/providers.ts';
import { t } from '../i18n/index.ts';
import { capitalized, formatAgo, formatDollars, liveQuota, quotaWindowName, resetLabel, usageLevel } from '../lib/format.ts';
import { useMedia } from '../lib/media.ts';
import { useNow } from '../lib/useNow.ts';
import { useSessions } from '../state/sessions.ts';
import { AccountActionItems, LogoutWarning, SignInButton } from './AccountAction.tsx';
import { AccountDialog } from './AccountDialog.tsx';
import { AgentLimitRow, AgentRow, ImageAgentRows } from './AgentAccounts.tsx';
import { AgentBadge } from './AgentBadge.tsx';
import { amountText, spentText, uncountedMark, uncountedText } from '../state/account-spend.ts';
import { agentName } from '../state/agent-name.ts';
import { limitWindowName, limitWindowShort, liveLimits, shortestLimit } from '../state/agent-usage.ts';
import { isLimited } from '../state/scope.ts';
import { agentDefault } from '../state/agent-accounts.ts';
import { AutomatonIcon, ChartIcon, CheckIcon, ChevronDownIcon, ClaudeIcon, ClockIcon, ItsMeIcon, KeyIcon, MoreIcon, PencilIcon, PROVIDER_ICONS, RefreshIcon, RemoveIcon, SettingsIcon, StarIcon, LoginIcon } from './Icons.tsx';
import { Row } from './PrefsRow.tsx';
import { RelayMoves, RosterHead, RosterRow, RosterUsage } from './Roster.tsx';
import { type RelayPlace, useRelayOrder } from './useRelayOrder.ts';
import { Ring } from './QuotaMeter.tsx';
import { Switch } from './Switch.tsx';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';

export const accountName = (account: Pick<AccountInfo, 'name'>) => account.name || t.common.accounts.main;

const percent = (utilization: number) => Math.min(100, Math.max(0, Math.round(utilization * 100)));

/** Its five hours (none on a plan without them) and fullest longer window, in percent; null before Claude Code sent any. */
export function usageOf(account: AccountInfo): { fiveHour: number | null; week: number | null } | null {
  if (!account.quota) return null;
  const quota = liveQuota(account.quota, Date.now());
  const longer = quota.windows.filter((window) => window.name !== 'five_hour').reduce((most, window) => Math.max(most, window.utilization), -1);
  if (quota.fiveHour === null && longer < 0) return null;
  return { fiveHour: quota.fiveHour === null ? null : percent(quota.fiveHour), week: longer < 0 ? null : percent(longer) };
}

/** The account's ring: its five hours, or its fullest window on a plan without them. */
function MainRing({ quota: reported }: { quota: Quota }) {
  const quota = liveQuota(reported, Date.now());
  const fullest = quota.windows.reduce<Quota['windows'][number] | null>((most, window) => (!most || window.utilization > most.utilization ? window : most), null);
  if (quota.fiveHour !== null) return <Ring name="five_hour" utilization={quota.fiveHour} />;
  return fullest ? <Ring name={fullest.name} utilization={fullest.utilization} /> : null;
}

const STALE_MS = 60 * 60_000;

const fullestOf = (windows: QuotaWindow[]) => windows.reduce<QuotaWindow | null>((most, window) => (!most || window.utilization > most.utilization ? window : most), null);

function windowsOf(quota: Quota): { five: QuotaWindow | null; longer: QuotaWindow | null } {
  const five = quota.windows.find((window) => window.name === 'five_hour') ?? (quota.fiveHour === null ? null : { name: 'five_hour', utilization: quota.fiveHour, resetsAt: quota.resetsAt });
  return { five, longer: fullestOf(quota.windows.filter((window) => window.name !== 'five_hour')) };
}

interface UsageWindow { label: string; name: string; value: number; reset: string; tag?: string }
interface UsageRow {
  key: string; name: string; badge: ReactNode; checked: boolean; disabled: boolean; choose: () => void;
  meta: string; five: UsageWindow | null; longer: UsageWindow | null; windows: UsageWindow[]; note?: string; hint?: string; seen?: string; uncounted?: string;
  spent?: { amount: string; budget: string; value: number };
}

const meterLevel = (value: number) => (value >= 90 ? 'high' : value >= 70 ? 'rising' : undefined);

function UsageCell({ value, wide = false, children }: { value: number; wide?: boolean; children: ReactNode }) {
  return (
    <span className="cp-usage-row__cell" data-wide={wide || undefined} data-level={meterLevel(value)}>
      <b>{children}</b>
      <span className="cp-usage-row__bar" style={{ '--fill': `${value}%` } as CSSProperties} />
    </span>
  );
}

function accountRow(account: AccountInfo, now: number): Omit<UsageRow, 'checked' | 'choose' | 'badge'> {
  const words = t.common.accounts;
  const moved = accountMoved(account);
  const row = { key: account.id, name: accountName(account), disabled: needsSignIn(account), five: null, longer: null, windows: [] };
  if (account.api) {
    const { provider, budget } = account.api;
    const spent = account.spent ?? 0;
    const meta = [row.name !== words.providers[provider] && words.providers[provider], spentText(account)].filter(Boolean).join(' · ');
    if (!account.loggedIn) return { ...row, meta, note: words.noKey };
    // the row's columns are too narrow for the warning after the amount: it goes under the name
    const uncounted = uncountedMark(account);
    if (!budget) return { ...row, meta, uncounted, note: amountText(account) };
    return { ...row, meta, uncounted, spent: { amount: formatDollars(spent), budget: formatDollars(budget), value: Math.min(100, Math.round((spent / budget) * 100)) } };
  }
  const meta = [account.plan, account.email].filter(Boolean).join(' · ');
  if (needsSignIn(account)) return { ...row, meta, note: account.expired ? words.expired : words.signedOut, hint: words.signInHint };
  const quota = account.quota ? liveQuota(account.quota, now) : null;
  const shown = (window: QuotaWindow): UsageWindow => ({
    label: window.name === 'five_hour' ? words.fiveHour : window.name === 'seven_day' ? capitalized(words.week) : quotaWindowName(window.name),
    name: window.name, value: percent(window.utilization), reset: window.resetsAt ? t.common.quota.resetsAt(resetLabel(window.resetsAt, new Date(now))) : t.common.quota.resetUnknown,
  });
  const { five, longer } = quota ? windowsOf(quota) : { five: null, longer: null };
  const seenAt = account.quota?.seenAt;
  return {
    ...row, meta, five: five && shown(five), longer: longer && shown(longer), windows: [...(five ? [five] : []), ...(quota?.windows ?? []).filter((window) => window.name !== 'five_hour')].map(shown),
    note: moved ? words.toConfirm : five || longer ? undefined : words.noUsageShort, hint: moved ? words.movedShort : undefined,
    seen: seenAt !== undefined && now - seenAt > STALE_MS ? words.seen(formatAgo(now - seenAt)) : undefined,
  };
}

const FIVE_HOURS = 300;
const WEEK = 10_080;
const agentWindow = (minutes: number) => (minutes === FIVE_HOURS ? t.common.accounts.fiveHour : capitalized(minutes === WEEK ? t.common.accounts.week : limitWindowName(minutes)));

export function agentRow(cli: WorkerCli, name: string, ready: boolean, details: WorkerDetails | undefined, now: number): Omit<UsageRow, 'checked' | 'choose' | 'badge'> {
  const words = t.common.accounts;
  if (!ready) return { key: cli, name, disabled: true, meta: words.agents.kind, five: null, longer: null, windows: [], note: words.signedOut, hint: words.signInHint };
  const limits = liveLimits(details?.limits ?? [], now);
  const shown = (limit: WorkerLimit): UsageWindow => ({
    label: agentWindow(limit.windowMinutes), name: String(limit.windowMinutes), value: Math.min(100, Math.max(0, Math.round(limit.percent))), reset: t.common.quota.resetsAt(resetLabel(limit.resetsAt, new Date(now))),
    tag: limit.windowMinutes === FIVE_HOURS || limit.windowMinutes === WEEK ? undefined : limitWindowShort(limit.windowMinutes),
  });
  const five = limits.find((limit) => limit.windowMinutes === FIVE_HOURS);
  const longer = limits.filter((limit) => limit !== five).reduce<WorkerLimit | null>((most, limit) => (!most || limit.percent > most.percent ? limit : most), null);
  return {
    key: cli, name, disabled: false, meta: words.agents.ready(details?.plan && capitalized(details.plan)), five: five ? shown(five) : null, longer: longer && shown(longer), windows: limits.map(shown),
    note: limits.length ? undefined : tellsUsage(cli) ? words.noUsageShort : words.silentUsage,
  };
}

/** The switcher's rows, accounts and agents alike: the default one first, those signed out last, the rest of each on hover. */
function UsageRows({ accounts, value, agent, onChoose, onChooseAgent }: { accounts: AccountInfo[]; value: string; agent: WorkerCli | null; onChoose: (id: string) => void; onChooseAgent: (cli: WorkerCli) => void }) {
  const now = useNow(60_000);
  const status = useSessions((s) => s.workerStatus);
  const details = useSessions((s) => s.workerDetails);
  const preferences = useSessions((s) => s.preferences);
  const limited = useSessions((s) => isLimited(s.scope));
  const [pointed, setPointed] = useState<{ key: string; top: number } | null>(null);
  const [edges, setEdges] = useState({ above: false, below: false });
  const list = useRef<HTMLDivElement>(null);
  const words = t.common.accounts;
  const agents = limited ? NO_AGENTS : agentClis(preferences).filter((cli) => status[cli] && agentOn(cli, preferences));
  const rank = (row: UsageRow) => (row.checked ? 0 : row.disabled ? 2 : 1);
  const rows: UsageRow[] = [
    ...accounts.map((account) => ({ ...accountRow(account, now), badge: <AccountBadge account={account} />, checked: !agent && account.id === value, choose: () => onChoose(account.id) })),
    ...agents.map((cli) => ({ ...agentRow(cli, agentName(cli, preferences), status[cli] === 'ready', details[cli], now), badge: <AgentBadge cli={cli} missing={false} />, checked: cli === agent, choose: () => onChooseAgent(cli) })),
  ].sort((a, b) => rank(a) - rank(b));
  const measure = useCallback(() => {
    const element = list.current;
    if (!element) return;
    const above = element.scrollTop > 1, below = element.scrollHeight - element.scrollTop - element.clientHeight > 1;
    setEdges((was) => (was.above === above && was.below === below ? was : { above, below }));
  }, []);
  useLayoutEffect(() => {
    measure();
    const observer = new ResizeObserver(measure);
    if (list.current) observer.observe(list.current);
    return () => observer.disconnect();
  }, [measure, rows.length]);
  const point = (key: string, element: HTMLElement) => {
    const menu = element.closest('.cp-account__menu');
    if (menu) setPointed({ key, top: element.getBoundingClientRect().top - menu.getBoundingClientRect().top });
  };
  const detailed = pointed && rows.find((row) => row.key === pointed.key);
  return (
    <div className="cp-usage-rows" onPointerLeave={() => setPointed(null)}>
      <div className="cp-usage-rows__list" ref={list} data-above={edges.above || undefined} data-below={edges.below || undefined} onScroll={() => { measure(); setPointed(null); }}>
        <p className="cp-usage-rows__head"><span>{words.heading}</span><span aria-hidden="true">{words.fiveHour}</span><span aria-hidden="true">{capitalized(words.week)}</span></p>
        {rows.map((row) => (
          <button
            key={row.key} type="button" role="menuitemradio" aria-checked={row.checked} aria-disabled={row.disabled || undefined} className="cp-usage-row"
            aria-label={[row.name, row.spent ? words.spent(row.spent.amount, row.spent.budget) : row.note, row.uncounted, words.usage(row.five?.value ?? null, null), row.longer && `${row.longer.label} ${t.common.percent(row.longer.value)}`].filter(Boolean).join(' · ')}
            onPointerEnter={(event) => { if (event.pointerType === 'mouse') point(row.key, event.currentTarget); }}
            onFocus={(event) => { if (event.currentTarget.matches(':focus-visible')) point(row.key, event.currentTarget); }} onBlur={() => setPointed(null)}
            onClick={() => { if (!row.disabled) row.choose(); }}
          >
            {row.badge}
            <span className="cp-usage-row__name">{row.name}{row.uncounted && <small>{row.uncounted}</small>}</span>
            {row.note ? <span className="cp-usage-row__note">{row.note}</span>
              : row.spent ? <UsageCell value={row.spent.value} wide>{row.spent.amount} <small>{words.ofBudget(row.spent.budget)}</small></UsageCell>
              : (
                <>
                  {row.five ? <UsageCell value={row.five.value}>{t.common.percent(row.five.value)}</UsageCell> : <span />}
                  {row.longer ? <UsageCell value={row.longer.value}>{row.longer.tag && <small>{row.longer.tag} · </small>}{t.common.percent(row.longer.value)}</UsageCell> : <span />}
                </>
              )}
            {row.checked && <CheckIcon />}
          </button>
        ))}
      </div>
      {pointed && detailed && <UsageDetails row={detailed} top={pointed.top} />}
    </div>
  );
}

function UsageDetails({ row, top }: { row: UsageRow; top: number }) {
  const card = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const element = card.current, menu = element?.closest('.cp-account__menu');
    if (!element || !menu) return;
    const room = document.documentElement.clientHeight - 8 - menu.getBoundingClientRect().top - element.offsetHeight;
    element.style.top = `${Math.round(Math.min(top, room))}px`;
  }, [top, row]);
  return (
    <div className="cp-usage-details" role="tooltip" ref={card}>
      <strong>{row.name}</strong>
      <span className="cp-usage-details__meta">{row.meta}</span>
      {row.hint && <span className="cp-usage-details__meta">{row.hint}</span>}
      {row.windows.length > 0 && (
        <div className="cp-usage-details__windows">
          {row.windows.map((window) => <Fragment key={window.name}><span>{window.label}</span><b data-level={meterLevel(window.value)}>{t.common.percent(window.value)}</b><span>{window.reset}</span></Fragment>)}
        </div>
      )}
      {row.seen && <span className="cp-usage-details__seen"><ClockIcon />{row.seen}</span>}
    </div>
  );
}

function RingedAgent({ cli }: { cli: WorkerCli }) {
  const now = useNow(60_000);
  const details = useSessions((s) => s.workerDetails[cli]);
  const limit = shortestLimit(liveLimits(details?.limits ?? [], now));
  return <Ringed utilization={limit ? limit.percent / 100 : null}><AgentBadge cli={cli} missing={false} /></Ringed>;
}

function RingedBadge({ account }: { account: AccountInfo }) {
  const now = useNow(60_000);
  const quota = account.quota && !account.api ? liveQuota(account.quota, now) : null;
  const { five, longer } = quota ? windowsOf(quota) : { five: null, longer: null };
  const shown = five ?? longer;
  return <Ringed utilization={shown ? shown.utilization : null}><AccountBadge account={account} /></Ringed>;
}

function Ringed({ utilization, children }: { utilization: number | null; children: ReactNode }) {
  return (
    <span className="cp-account__ringed" data-level={utilization === null ? undefined : usageLevel(utilization)}>
      {utilization !== null && (
        <svg viewBox="0 0 30 30" aria-hidden="true">
          <circle cx="15" cy="15" r="13.5" pathLength={100} />
          <circle cx="15" cy="15" r="13.5" pathLength={100} strokeDasharray={`${percent(utilization)} 100`} />
        </svg>
      )}
      {children}
    </span>
  );
}

export function keyModels(models: ApiModels): (readonly [string, string])[] {
  const seen = new Set<string>();
  return MODEL_ALIASES.flatMap((alias) => {
    const name = models[alias];
    if (!name || seen.has(name)) return [];
    seen.add(name);
    return [[alias, name] as const];
  });
}

/** The default account while it is still there, else the main one. */
export function useDefaultAccount(): string {
  return useSessions((s) => (s.accounts.some((account) => account.id === s.preferences.defaultAccount) ? s.preferences.defaultAccount : MAIN_ACCOUNT));
}

export function AccountBadge({ account }: { account: AccountInfo }) {
  const Mark = account.api ? PROVIDER_ICONS[account.api.provider] : ClaudeIcon;
  return <span className="cp-account__badge" data-color={account.api ? undefined : account.color ?? 'orange'} data-provider={account.api?.provider} aria-hidden="true"><Mark /></span>;
}

function defaultFirst(accounts: AccountInfo[], chosen: string): AccountInfo[] {
  return [...accounts].sort((a, b) => Number(b.id === chosen) - Number(a.id === chosen));
}

const NO_AGENTS: readonly WorkerCli[] = [];

/** The agents a new session can start on: signed in, on, and never from a phone without full access. */
export function useReadyAgents(): readonly WorkerCli[] {
  const status = useSessions((s) => s.workerStatus);
  const preferences = useSessions((s) => s.preferences);
  const limited = useSessions((s) => isLimited(s.scope));
  return limited ? NO_AGENTS : agentClis(preferences).filter((cli) => status[cli] === 'ready' && agentOn(cli, preferences));
}

/** Whether new sessions have more than one account or agent to start on: the switcher then carries the usage. */
export function useSeveralAccounts(): boolean {
  const agents = useReadyAgents();
  return useSessions((s) => s.accounts.length > 0 && s.accounts.length + agents.length > 1);
}

export function AccountSwitcher() {
  const chosen = useDefaultAccount();
  const store = useSessions.getState;
  const agents = useReadyAgents();
  const wanted = useSessions((s) => s.preferences.defaultProvider);
  const agent = agents.find((cli) => cli === wanted) ?? null;
  return (
    <AccountMenu
      usage value={chosen} agents={agents} agent={agent}
      onChange={(id) => store().setPreferences({ defaultAccount: id, ...(wanted && wanted !== 'claude' ? { defaultProvider: 'claude' as const } : {}) })}
      onChooseAgent={(cli) => store().setPreferences({ defaultProvider: cli })}
    />
  );
}

const storedOf = (id: string) => (id === MAIN_ACCOUNT ? 'main' : id);
const idOf = (stored: string) => (stored === 'main' ? MAIN_ACCOUNT : stored);

export function AccountMenu({ value, onChange, compact = false, field = false, usage = false, inherit, allowed, agents = NO_AGENTS, agent = null, onChooseAgent, heading = t.common.accounts.heading, label = t.common.accounts.button }: {
  value: string; onChange: (id: string) => void; compact?: boolean; field?: boolean; usage?: boolean; inherit?: string; allowed?: (account: AccountInfo) => boolean;
  agents?: readonly WorkerCli[]; agent?: WorkerCli | null; onChooseAgent?: (cli: WorkerCli) => void; heading?: string; label?: (name: string) => string;
}) {
  const preferences = useSessions((s) => s.preferences);
  const accounts = defaultFirst(useSessions((s) => s.accounts), useDefaultAccount());
  const [ownOpen, setOwnOpen] = useState(false);
  const usageOpen = useSessions((s) => s.usageOpen);
  const open = usage ? usageOpen : ownOpen;
  const setOpen = usage ? useSessions.getState().openUsage : setOwnOpen;
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), [setOpen]);
  useDismiss(open, box, close);
  useMenuBelow(open && field, box, menu);
  if (!accounts.length || accounts.length + agents.length < 2) return null;
  const inherited = inherit !== undefined && value === '';
  const current = inherited || agent ? null : accounts.find((account) => account.id === (inherit === undefined ? value : idOf(value))) ?? accounts[0]!;
  const words = t.common.accounts;
  const store = useSessions.getState;
  const shown = agent ? agentName(agent, preferences) : current ? accountName(current) : inherit!;
  const signedOut = !!current && needsSignIn(current);
  const used = usage && current ? usageOf(current) : null;
  const title = [label(shown), signedOut && (current.expired ? words.expired : words.signedOut), used && words.usage(used.fiveHour, used.week)].filter(Boolean).join(' · ');
  const choose = (id: string) => { onChange(inherit === undefined ? id : storedOf(id)); setOpen(false); };
  return (
    <div className="cp-account" data-compact={compact || undefined} data-field={field || undefined} data-usage={usage || undefined} ref={box}>
      <button type="button" className="cp-account__trigger" aria-expanded={open} aria-haspopup="menu" aria-label={title} title={title} data-signed-out={signedOut || undefined} onClick={() => setOpen(!open)}>
        {agent ? <RingedAgent cli={agent} /> : current ? (usage ? <RingedBadge account={current} /> : <AccountBadge account={current} />) : <span className="cp-account__badge" data-inherit aria-hidden="true"><ItsMeIcon /></span>}
        {!compact && <span className="cp-account__name">{shown}</span>}
        <ChevronDownIcon />
      </button>
      {open && (
        <div className="cp-account__menu" role="menu" aria-label={heading} ref={menu} popover={field ? 'manual' : undefined}>
          {usage ? <UsageRows accounts={accounts} value={value} agent={agent} onChoose={choose} onChooseAgent={(cli) => { onChooseAgent?.(cli); setOpen(false); }} /> : <p className="cp-account__heading">{heading}</p>}
          {inherit !== undefined && (
            <button type="button" role="menuitemradio" aria-checked={inherited} className="cp-account__item" onClick={() => { onChange(''); setOpen(false); }}>
              <span className="cp-account__badge" data-inherit aria-hidden="true"><ItsMeIcon /></span>
              <span className="cp-account__text"><span className="cp-account__title">{inherit}</span></span>
              {inherited && <CheckIcon />}
            </button>
          )}
          {!usage && accounts.map((account) => (
            <button
              key={account.id} type="button" role="menuitemradio" aria-checked={!inherited && account.id === current?.id} className="cp-account__item"
              disabled={needsSignIn(account) || (allowed ? !allowed(account) : false)} onClick={() => choose(account.id)}
            >
              <AccountBadge account={account} />
              <span className="cp-account__text">
                <span className="cp-account__title">{accountName(account)}</span>
                <span className="cp-account__meta">{accountMoved(account) ? words.movedShort : account.expired ? words.expired : account.api ? [accountName(account) !== words.providers[account.api.provider] && words.providers[account.api.provider], spentText(account)].filter(Boolean).join(' · ') : account.loggedIn ? [account.plan, account.email].filter(Boolean).join(' · ') : words.signedOut}</span>
              </span>
              {account.quota && <MainRing quota={account.quota} />}
              {!inherited && account.id === current?.id && <CheckIcon />}
            </button>
          ))}
          <div className="cp-account__separator" />
          {usage && <button type="button" className="cp-account__link" onClick={() => { setOpen(false); store().openSettings(true, 'usage'); }}><ChartIcon />{words.detailedUsage}</button>}
          <button type="button" className="cp-account__link" onClick={() => { setOpen(false); store().openSettings(true, 'accounts'); }}>{usage && <SettingsIcon />}{words.manage}</button>
        </div>
      )}
    </div>
  );
}

/** Settings > Accounts: each account with its usage, the default one, and the way to add, sign in again or remove one. */
export function AccountsPanel() {
  const accounts = useSessions((s) => s.accounts);
  const sessions = useSessions((s) => s.sessions);
  const counts = useMemo(() => Object.values(sessions).reduce<Record<string, number>>((all, session) => {
    if (session.machine) return all;
    const id = session.account ?? MAIN_ACCOUNT;
    all[id] = (all[id] ?? 0) + 1;
    return all;
  }, {}), [sessions]);
  const chosen = useDefaultAccount();
  const fallback = useSessions((s) => s.preferences.accountFallback);
  const automata = useSessions((s) => s.preferences.automataAccount);
  const agentChosen = useSessions((s) => agentDefault(s.preferences, s.workerStatus));
  const agentsReady = useSessions((s) => agentClis(s.preferences).some((cli) => s.workerStatus[cli] === 'ready'));
  const [editing, setEditing] = useState<AccountInfo | null>(null);
  const words = t.common.accounts;
  const store = useSessions.getState;
  const { relays, place } = useRelayOrder();
  const touch = useMedia('(pointer: coarse)');
  const severalRelays = accounts.length > 1 || agentsReady;
  return (
    <>
      <section className="cp-prefs__group" id="setting-providerFallbackOrder" aria-label={t.settings.prefs.groups.accounts}>
        <h4 className="cp-prefs__group-title">{t.settings.prefs.groups.accounts}</h4>
        {severalRelays && <p className="cp-trigger__note">{touch ? words.agents.relayNote : `${words.agents.relayNote} ${words.agents.relayDrag}`}</p>}
        <div className="cp-roster" role="list" data-alone={!severalRelays || undefined}>
          <RosterHead relays={severalRelays} />
          {relays.map((relay) => {
            if (isWorkerCli(relay)) return <AgentRow key={relay} cli={relay} isDefault={relay === agentChosen} place={severalRelays ? place(relay) : null} />;
            const account = accounts.find((each) => accountRelay(each.id) === relay);
            return account && <AccountRow key={relay} account={account} isDefault={!agentChosen && account.id === chosen} count={counts[account.id] ?? 0} place={severalRelays ? place(relay) : null} onEdit={() => setEditing(account)} />;
          })}
        </div>
      </section>
      {editing && <AccountDialog account={editing} onClose={() => setEditing(null)} />}
      {severalRelays && (
        <section className="cp-prefs__group" aria-label={words.atLimit}>
          <h4 className="cp-prefs__group-title">{words.atLimit}</h4>
          <div className="cp-prefs__card">
            {accounts.length > 1 && (
              <Row id="accountFallback" icon={<RefreshIcon />} title={words.fallback} hint={words.fallbackHint}>
                <Switch checked={fallback} label={words.fallback} onChange={(checked) => store().setPreferences({ accountFallback: checked })} />
              </Row>
            )}
            <AgentLimitRow />
          </div>
        </section>
      )}
      <section className="cp-prefs__group" aria-label={words.uses}>
        <h4 className="cp-prefs__group-title">{words.uses}</h4>
        <div className="cp-prefs__card">
          {accounts.length > 1 && (
            <Row id="automataAccount" icon={<AutomatonIcon />} title={words.automata} hint={words.automataHint}>
              <AccountMenu field value={automata} inherit={words.automataDefault} heading={words.automata} label={(name) => `${words.automata}: ${name}`} onChange={(id) => store().setPreferences({ automataAccount: id })} />
            </Row>
          )}
          <ImageAgentRows />
        </div>
      </section>
    </>
  );
}

function AccountRow({ account, isDefault, count, place, onEdit }: { account: AccountInfo; isDefault: boolean; count: number; place: RelayPlace | null; onEdit: () => void }) {
  const now = useNow(60_000);
  const [open, setOpen] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [warned, setWarned] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => { setOpen(false); setRemoving(false); }, []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu);
  const words = t.common.accounts;
  const store = useSessions.getState;
  const name = accountName(account);
  const main = account.id === MAIN_ACCOUNT;
  const usage = account.api ? null : usageOf(account);
  const signedOut = !account.api && needsSignIn(account);
  const near = !signedOut && !!usage && Math.max(usage.fiveHour ?? 0, usage.week ?? 0) >= 90;
  const uncounted = uncountedText(account);
  const rename = () => {
    if (renaming === null) return;
    const trimmed = renaming.trim();
    if (trimmed || main) store().renameAccount(account.id, trimmed);
    setRenaming(null);
  };
  const pick = (action: () => void) => () => { close(); action(); };
  const hint = account.api
    ? [account.loggedIn ? words.kinds.api : words.noKey, isFreeApi(account.api) ? words.onThisComputer : words.payAsYouGo, count > 0 && words.sessions(count)]
    : account.busy === 'login' ? [words.signingIn] : account.expired ? [account.email, words.expiredHint] : account.loggedIn ? [account.plan && words.plan(capitalized(account.plan)), account.email, count > 0 && words.sessions(count)] : [words.signedOut];
  const usageRow = accountRow(account, now);
  const title = renaming !== null ? (
    <form className="cp-accounts__rename" onSubmit={(event) => { event.preventDefault(); rename(); }}>
      <input
        value={renaming} maxLength={40} aria-label={words.name} placeholder={main ? words.main : words.namePlaceholder} autoFocus
        onChange={(event) => setRenaming(event.target.value)} onBlur={rename}
        onKeyDown={(event) => { if (event.key === 'Escape') { event.stopPropagation(); setRenaming(null); } }}
      />
    </form>
  ) : (
    <>
      <b>{name}</b>
      {isDefault && account.loggedIn && <span className="cp-accounts__tag">{words.isDefault}</span>}
      {near && <span className="cp-accounts__tag" data-tone="error">{words.nearLimit}</span>}
    </>
  );
  return (
    <RosterRow
      id={`setting-account-${account.id || 'main'}`} badge={<AccountBadge account={account} />} name={name} place={place} isDefault={isDefault} title={title}
      meta={<>{hint.filter(Boolean).join(' · ')}{account.failed && <span className="cp-accounts__failed" role="status">{account.failed}</span>}{uncounted && <span className="cp-accounts__failed" role="status">{uncounted}</span>}</>}
      usage={<RosterUsage five={usageRow.five} longer={usageRow.longer} spent={usageRow.spent}>{signedOut ? <SignInButton account={account} primary /> : account.api && !usageRow.spent ? amountText(account) : !account.api && !usage ? words.noUsageShort : undefined}</RosterUsage>}
      menu={(
      <div className="cp-accounts__more" ref={box}>
        <button type="button" className="cp-icon-button" aria-expanded={open} aria-haspopup="menu" aria-label={words.more(name)} title={words.more(name)} onClick={() => (open ? close() : setOpen(true))}><MoreIcon /></button>
        {open && (
          <div className="cp-detail__menu cp-accounts__menu" role="menu" aria-label={words.more(name)} ref={menu} popover="manual">
            {!needsSignIn(account) && !isDefault && <button type="button" role="menuitem" onClick={pick(() => store().setPreferences({ defaultAccount: account.id, defaultProvider: 'claude' }))}><StarIcon />{words.makeDefault}</button>}
            <button type="button" role="menuitem" onClick={pick(() => setRenaming(account.name))}><PencilIcon />{words.rename}</button>
            <RelayMoves place={place} close={close} />
            {!account.api && (
              <div className="cp-accounts__colors" role="group" aria-label={words.color}>
                <span>{words.color}</span>
                {ACCOUNT_COLORS.map((color) => <button key={color} type="button" role="menuitemradio" aria-checked={color === (account.color ?? 'orange')} aria-label={words.colors[color]} title={words.colors[color]} data-color={color} onClick={() => store().setAccountColor(account.id, color)} />)}
              </div>
            )}
            {account.api && <button type="button" role="menuitem" onClick={pick(onEdit)}><KeyIcon />{words.edit}</button>}
            {main && <AccountActionItems onPick={close} onLogout={() => setWarned(true)} />}
            {!main && !account.api && (
              <button type="button" role="menuitem" onClick={pick(() => store().accountLogin(account.id))}><LoginIcon />{account.loggedIn ? words.signInAgain : words.login}</button>
            )}
            {!main && (removing
              ? <button type="button" role="menuitem" data-variant="danger" onClick={pick(() => store().removeAccount(account.id))}><RemoveIcon />{words.confirmRemove}</button>
              : <button type="button" role="menuitem" data-variant="danger" disabled={!!account.busy} onClick={() => setRemoving(true)}><RemoveIcon />{words.remove}</button>)}
          </div>
        )}
      </div>
      )}
    >
      {accountMoved(account) && (
        <div className="cp-accounts__moved" role="alert">
          <span>{words.moved(account.pinnedEmail ?? '', account.email ?? '')}</span>
          <button type="button" className="cp-button" data-size="small" onClick={() => store().confirmAccount(account.id)}>{words.confirmMoved}</button>
        </div>
      )}
      {warned && <LogoutWarning onClose={() => setWarned(false)} />}
    </RosterRow>
  );
}
