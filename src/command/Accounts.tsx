// The Claude accounts: the header's switch of the account new sessions start on, and Settings > Accounts, where they
// are added (signed in in the browser), made the default, signed in again or removed (server/accounts.ts).
import { useCallback, useMemo, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { WORKER_CLIS, type WorkerCli } from '../../shared/protocol.ts';
import { isFreeApi, MODEL_ALIASES, type ApiModels } from '../../shared/api-accounts.ts';
import { accountMoved, MAIN_ACCOUNT, type AccountInfo, type Quota, type QuotaWindow } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { capitalized, formatAgo, formatDollars, liveQuota, quotaWindowName, resetLabel, usageLevel } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { useSessions } from '../state/sessions.ts';
import { AccountActionItems, LogoutWarning } from './AccountAction.tsx';
import { AccountDialog } from './AccountDialog.tsx';
import { Meter } from './AccountMeter.tsx';
import { AgentBadge, AgentLimitRow, AgentRow, ImageAgentSection, useAgentRows } from './AgentAccounts.tsx';
import { accountKey, accountOfKey, agentKey, agentOfKey, agentsInOrder, movedRow, type RowKey, rowOrder } from '../../shared/account-order.ts';
import { type Sortable, useSortableRow } from './SortableRow.tsx';
import { agentName } from '../state/agent-name.ts';
import { limitWindowName, liveLimits, shortestLimit } from '../state/agent-usage.ts';
import { agentOn } from '../state/queue.ts';
import { isLimited } from '../state/scope.ts';
import { agentDefault } from '../state/agent-accounts.ts';
import { AutomatonIcon, ChartIcon, CheckIcon, ChevronDownIcon, ChevronUpIcon, ClockIcon, ItsMeIcon, KeyIcon, LoginIcon, MoreIcon, PROVIDER_ICONS, PencilIcon, RefreshIcon, RemoveIcon, SettingsIcon, StarIcon } from './Icons.tsx';
import { Row } from './PrefsRow.tsx';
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

function UsageMeter({ label, value, note }: { label: string; value: number; note?: string }) {
  return (
    <span className="cp-account__meter" data-level={value >= 90 ? 'high' : value >= 70 ? 'rising' : undefined}>
      <span className="cp-account__meter-top"><span>{label}</span><b>{t.common.percent(value)}</b></span>
      <span className="cp-account__meter-bar" style={{ '--fill': `${value}%` } as CSSProperties} />
      {note && <span className="cp-account__meter-note">{note}</span>}
    </span>
  );
}

function AccountUsage({ account }: { account: AccountInfo }) {
  const now = useNow(60_000);
  const words = t.common.accounts;
  if (account.api) {
    const budget = account.api.budget;
    if (!budget) return null;
    return <span className="cp-account__usage" data-single><UsageMeter label={words.thisMonth} value={Math.min(100, Math.round(((account.spent ?? 0) / budget) * 100))} /></span>;
  }
  if (!account.loggedIn) return null;
  if (!account.quota) return <span className="cp-account__usage-none">{words.noUsage}</span>;
  const quota = liveQuota(account.quota, now);
  const { five, longer } = windowsOf(quota);
  const date = new Date(now);
  const reset = (window: QuotaWindow) => (window.resetsAt ? resetLabel(window.resetsAt, date) : t.common.quota.resetUnknown);
  const seenAt = account.quota.seenAt;
  const stale = seenAt !== undefined && now - seenAt > STALE_MS;
  const details = [...quota.windows.map((window) => `${quotaWindowName(window.name)}: ${t.common.percent(percent(window.utilization))}`), t.common.quota.note].join('\n');
  return (
    <span className="cp-account__usage" title={details}>
      {five && <UsageMeter label={words.fiveHour} value={percent(five.utilization)} note={reset(five)} />}
      {longer && <UsageMeter label={longer.name === 'seven_day' ? capitalized(words.week) : t.focus.quotaShort[longer.name] ?? quotaWindowName(longer.name)} value={percent(longer.utilization)} note={reset(longer)} />}
      {stale && <span className="cp-account__seen" title={words.seenHint}><ClockIcon />{words.seen(formatAgo(now - seenAt))}</span>}
    </span>
  );
}

const FIVE_HOURS = 300;
const WEEK = 10_080;
const agentWindow = (minutes: number) => (minutes === FIVE_HOURS ? t.common.accounts.fiveHour : capitalized(minutes === WEEK ? t.common.accounts.week : limitWindowName(minutes)));

function AgentUsage({ cli }: { cli: WorkerCli }) {
  const now = useNow(60_000);
  const details = useSessions((s) => s.workerDetails[cli]);
  const limits = liveLimits(details?.limits ?? [], now);
  if (!limits.length) return <span className="cp-account__usage-none">{t.common.accounts.noUsage}</span>;
  return (
    <span className="cp-account__usage" data-single={limits.length === 1 || undefined}>
      {limits.map((limit) => <UsageMeter key={limit.windowMinutes} label={agentWindow(limit.windowMinutes)} value={Math.round(limit.percent)} note={resetLabel(limit.resetsAt, new Date(now))} />)}
    </span>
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

export function spentText(account: AccountInfo) {
  const budget = account.api?.budget;
  return t.common.accounts.spent(formatDollars(account.spent ?? 0), budget ? formatDollars(budget) : null);
}

/** The default account while it is still there, else the main one. */
export function useDefaultAccount(): string {
  return useSessions((s) => (s.accounts.some((account) => account.id === s.preferences.defaultAccount) ? s.preferences.defaultAccount : MAIN_ACCOUNT));
}

export function AccountBadge({ account }: { account: AccountInfo }) {
  const Mark = account.api ? PROVIDER_ICONS[account.api.provider] : null;
  return (
    <span className="cp-account__badge" data-main={account.id === MAIN_ACCOUNT || undefined} data-provider={account.api?.provider} aria-hidden="true">
      {Mark ? <Mark /> : (account.name || account.email || accountName(account)).slice(0, 1).toUpperCase()}
    </span>
  );
}

function defaultFirst(accounts: AccountInfo[], chosen: string): AccountInfo[] {
  return [...accounts].sort((a, b) => Number(b.id === chosen) - Number(a.id === chosen));
}

const NO_AGENTS: readonly WorkerCli[] = [];

/** The agents a new session can start on: signed in, on, and never from a phone without full access. */
function useReadyAgents(): readonly WorkerCli[] {
  const status = useSessions((s) => s.workerStatus);
  const preferences = useSessions((s) => s.preferences);
  const limited = useSessions((s) => isLimited(s.scope));
  return limited ? NO_AGENTS : WORKER_CLIS.filter((cli) => status[cli] === 'ready' && agentOn(cli, preferences));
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
  const signedOut = !!current && !current.loggedIn;
  const used = usage && current ? usageOf(current) : null;
  const title = [label(shown), signedOut && words.signedOut, used && words.usage(used.fiveHour, used.week)].filter(Boolean).join(' · ');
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
          <p className="cp-account__heading">{heading}</p>
          {inherit !== undefined && (
            <button type="button" role="menuitemradio" aria-checked={inherited} className="cp-account__item" onClick={() => { onChange(''); setOpen(false); }}>
              <span className="cp-account__badge" data-inherit aria-hidden="true"><ItsMeIcon /></span>
              <span className="cp-account__text"><span className="cp-account__title">{inherit}</span></span>
              {inherited && <CheckIcon />}
            </button>
          )}
          {accounts.map((account) => (
            <button
              key={account.id} type="button" role="menuitemradio" aria-checked={!inherited && account.id === current?.id} className="cp-account__item"
              disabled={!account.loggedIn || (allowed ? !allowed(account) : false)} onClick={() => choose(account.id)}
            >
              <AccountBadge account={account} />
              <span className="cp-account__text">
                <span className="cp-account__title">{accountName(account)}</span>
                <span className="cp-account__meta">{accountMoved(account) ? words.movedShort : account.api ? [accountName(account) !== words.providers[account.api.provider] && words.providers[account.api.provider], spentText(account)].filter(Boolean).join(' · ') : account.loggedIn ? [account.plan, account.email].filter(Boolean).join(' · ') : words.signedOut}</span>
              </span>
              {!usage && account.quota && <MainRing quota={account.quota} />}
              {!inherited && account.id === current?.id && <CheckIcon />}
              {usage && <AccountUsage account={account} />}
            </button>
          ))}
          {agents.map((cli) => (
            <button key={cli} type="button" role="menuitemradio" aria-checked={cli === agent} className="cp-account__item" onClick={() => { onChooseAgent?.(cli); setOpen(false); }}>
              <AgentBadge cli={cli} missing={false} />
              <span className="cp-account__text">
                <span className="cp-account__title">{agentName(cli, preferences)}</span>
                <AgentPlan cli={cli} />
              </span>
              {cli === agent && <CheckIcon />}
              {usage && <AgentUsage cli={cli} />}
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

function AgentPlan({ cli }: { cli: WorkerCli }) {
  const plan = useSessions((s) => s.workerDetails[cli]?.plan);
  return <span className="cp-account__meta">{t.common.accounts.agents.ready(plan && capitalized(plan))}</span>;
}

/** Settings > Accounts: each account with its usage, the default one, and the way to add, sign in again or remove one. */
export function AccountsPanel() {
  const accounts = useSessions((s) => s.accounts);
  const sessions = useSessions((s) => s.sessions);
  const counts = useMemo(() => Object.values(sessions).reduce<Record<string, number>>((all, session) => {
    const id = session.account ?? MAIN_ACCOUNT;
    all[id] = (all[id] ?? 0) + 1;
    return all;
  }, {}), [sessions]);
  const chosen = useDefaultAccount();
  const fallback = useSessions((s) => s.preferences.accountFallback);
  const automata = useSessions((s) => s.preferences.automataAccount);
  const agentChosen = useSessions((s) => agentDefault(s.preferences, s.workerStatus));
  const agentsReady = useSessions((s) => WORKER_CLIS.some((cli) => s.workerStatus[cli] === 'ready'));
  const [editing, setEditing] = useState<AccountInfo | null>(null);
  const words = t.common.accounts;
  const store = useSessions.getState;
  const savedOrder = useSessions((s) => s.preferences.accountOrder);
  const agents = useAgentRows();
  const customName = useSessions((s) => s.preferences.customName);
  const mainFirst = [...accounts].sort((a, b) => Number(b.id === MAIN_ACCOUNT) - Number(a.id === MAIN_ACCOUNT));
  const listed = [...mainFirst.filter((account) => !account.api), ...mainFirst.filter((account) => account.api)];
  const order = rowOrder(savedOrder, listed.map((account) => account.id), agents.found);
  const move = (key: RowKey, to: number) => {
    const next = movedRow(order, key, to);
    store().setPreferences({ accountOrder: next, providerFallbackOrder: agentsInOrder(next) });
  };
  const sortable = (key: RowKey, name: string): Sortable => ({ key, index: order.indexOf(key), count: order.length, name, move });
  return (
    <>
      <section className="cp-prefs__group cp-accounts" aria-label={t.settings.prefs.sections.accounts}>
        <div className="cp-prefs__card">
          {order.length > 1 && <p className="cp-accounts__order-hint">{words.orderHint}</p>}
          {order.map((key) => {
            const cli = agentOfKey(key);
            if (cli) return <AgentRow key={key} cli={cli} isDefault={cli === agents.chosen} sortable={sortable(key, agentName(cli, { customName }))} order={order} />;
            const account = listed.find((each) => each.id === accountOfKey(key));
            if (!account) return null;
            return <AccountRow key={key} account={account} isDefault={!agentChosen && account.id === chosen} count={counts[account.id] ?? 0} onEdit={() => setEditing(account)} sortable={sortable(accountKey(account.id), accountName(account))} order={order} />;
          })}
          {agents.missing.map((cli) => <AgentRow key={agentKey(cli)} cli={cli} isDefault={false} />)}
        </div>
      </section>
      {editing && <AccountDialog account={editing} onClose={() => setEditing(null)} />}
      {(accounts.length > 1 || agentsReady) && (
        <section className="cp-prefs__group" aria-label={words.atLimit}>
          <h4 className="cp-prefs__group-title">{words.atLimit}</h4>
          <div className="cp-prefs__card">
            {accounts.length > 1 && (
              <Row id="accountFallback" icon={<RefreshIcon />} title={words.fallback} hint={words.fallbackHint}>
                <Switch checked={fallback} label={words.fallback} onChange={(checked) => store().setPreferences({ accountFallback: checked })} />
              </Row>
            )}
            <AgentLimitRow />
            {accounts.length > 1 && (
              <Row id="automataAccount" icon={<AutomatonIcon />} title={words.automata} hint={words.automataHint}>
                <AccountMenu field value={automata} inherit={words.automataDefault} heading={words.automata} label={(name) => `${words.automata}: ${name}`} onChange={(id) => store().setPreferences({ automataAccount: id })} />
              </Row>
            )}
          </div>
        </section>
      )}
      <ImageAgentSection />
    </>
  );
}

function AccountRow({ account, isDefault, count, onEdit, sortable, order = [] }: { account: AccountInfo; isDefault: boolean; count: number; onEdit: () => void; sortable?: Sortable; order?: readonly RowKey[] }) {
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
  const near = !!usage && Math.max(usage.fiveHour ?? 0, usage.week ?? 0) >= 90;
  const budget = account.api?.budget;
  const spent = account.spent ?? 0;
  const rename = () => {
    if (renaming === null) return;
    const trimmed = renaming.trim();
    if (trimmed || main) store().renameAccount(account.id, trimmed);
    setRenaming(null);
  };
  const pick = (action: () => void) => () => { close(); action(); };
  const { row, grip, moves } = useSortableRow(sortable, order);
  const hint = account.api
    ? [account.loggedIn ? words.kinds.api : words.noKey, isFreeApi(account.api) ? words.onThisComputer : words.payAsYouGo, count > 0 && words.sessions(count)]
    : account.busy === 'login' ? [words.signingIn] : account.loggedIn ? [account.plan && words.plan(capitalized(account.plan)), account.email, count > 0 && words.sessions(count)] : [words.signedOut];
  return (
    <div className="cp-prefs__row cp-accounts__row" data-default={isDefault || undefined} data-sortable={sortable ? true : undefined} {...row}>
      {grip}
      <AccountBadge account={account} />
      <div className="cp-prefs__row-text">
        {renaming !== null ? (
          <form className="cp-accounts__rename" onSubmit={(event) => { event.preventDefault(); rename(); }}>
            <input
              value={renaming} maxLength={40} aria-label={words.name} placeholder={main ? words.main : words.namePlaceholder} autoFocus
              onChange={(event) => setRenaming(event.target.value)} onBlur={rename}
              onKeyDown={(event) => { if (event.key === 'Escape') { event.stopPropagation(); setRenaming(null); } }}
            />
          </form>
        ) : (
          <span className="cp-prefs__row-title">
            {name}
            {account.api && name !== words.providers[account.api.provider] && <span className="cp-accounts__plan">{words.providers[account.api.provider]}</span>}
            {isDefault && account.loggedIn && <span className="cp-accounts__tag">{words.isDefault}</span>}
            {near && <span className="cp-accounts__tag" data-tone="error">{words.nearLimit}</span>}
          </span>
        )}
        <span className="cp-prefs__row-hint">{hint.filter(Boolean).join(' · ')}</span>
        {account.failed && <span className="cp-accounts__failed" role="status">{account.failed}</span>}
      </div>
      <div className="cp-accounts__meters">
        {account.api ? (
          <Meter label={spentText(account)} value={budget ? Math.min(100, Math.round((spent / budget) * 100)) : null} shown={budget ? undefined : ''} />
        ) : usage ? (
          <>
            <Meter label={words.fiveHour} value={usage.fiveHour} />
            <Meter label={words.week} value={usage.week} />
          </>
        ) : account.loggedIn && <span className="cp-accounts__no-usage">{words.noUsage}</span>}
      </div>
      <div className="cp-accounts__more" ref={box}>
        <button type="button" className="cp-icon-button" aria-expanded={open} aria-haspopup="menu" aria-label={words.more(name)} title={words.more(name)} onClick={() => (open ? close() : setOpen(true))}><MoreIcon /></button>
        {open && (
          <div className="cp-detail__menu cp-accounts__menu" role="menu" aria-label={words.more(name)} ref={menu} popover="manual">
            {account.loggedIn && !isDefault && <button type="button" role="menuitem" onClick={pick(() => store().setPreferences({ defaultAccount: account.id, defaultProvider: 'claude' }))}><StarIcon />{words.makeDefault}</button>}
            <button type="button" role="menuitem" onClick={pick(() => setRenaming(account.name))}><PencilIcon />{words.rename}</button>
            {moves?.up && <button type="button" role="menuitem" onClick={pick(moves.up)}><ChevronUpIcon />{words.agents.moveUp}</button>}
            {moves?.down && <button type="button" role="menuitem" onClick={pick(moves.down)}><ChevronDownIcon />{words.agents.moveDown}</button>}
            {account.api && <button type="button" role="menuitem" onClick={pick(onEdit)}><KeyIcon />{words.edit}</button>}
            {main && <AccountActionItems onPick={close} onLogout={() => setWarned(true)} />}
            {!main && !account.api && !account.loggedIn && (
              <button type="button" role="menuitem" disabled={!!account.busy} onClick={pick(() => store().accountLogin(account.id))}><LoginIcon />{words.login}</button>
            )}
            {!main && (removing
              ? <button type="button" role="menuitem" data-variant="danger" onClick={pick(() => store().removeAccount(account.id))}><RemoveIcon />{words.confirmRemove}</button>
              : <button type="button" role="menuitem" data-variant="danger" disabled={!!account.busy} onClick={() => setRemoving(true)}><RemoveIcon />{words.remove}</button>)}
          </div>
        )}
      </div>
      {accountMoved(account) && (
        <div className="cp-accounts__moved" role="alert">
          <span>{words.moved(account.pinnedEmail ?? '', account.email ?? '')}</span>
          <button type="button" className="cp-button" data-size="small" onClick={() => store().confirmAccount(account.id)}>{words.confirmMoved}</button>
        </div>
      )}
      {warned && <LogoutWarning onClose={() => setWarned(false)} />}
    </div>
  );
}
