// The Claude accounts: the header's switch of the account new sessions start on, and Settings > Accounts, where they
// are added (signed in in the browser), made the default, signed in again or removed (server/accounts.ts).
import { useCallback, useMemo, useRef, useState } from 'react';
import { MODEL_ALIASES, type ApiModels } from '../../shared/api-accounts.ts';
import { accountMoved, MAIN_ACCOUNT, type AccountInfo, type Quota } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { formatDollars, liveQuota } from '../lib/format.ts';
import { useSessions } from '../state/sessions.ts';
import { AccountAction } from './AccountAction.tsx';
import { AccountDialog } from './AccountDialog.tsx';
import { AutomatonIcon, CheckIcon, ChevronDownIcon, PencilIcon, PlusIcon, PROVIDER_ICONS, RefreshIcon, RemoveIcon } from './Icons.tsx';
import { Row } from './PrefsRow.tsx';
import { Ring } from './QuotaMeter.tsx';
import { Switch } from './Switch.tsx';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';

export const accountName = (account: Pick<AccountInfo, 'name'>) => account.name || t.common.accounts.main;

const percent = (utilization: number) => Math.min(100, Math.max(0, Math.round(utilization * 100)));

/** Its five hours (none on a plan without them) and fullest longer window, in percent; null before Claude Code sent any. */
function usageOf(account: AccountInfo): { fiveHour: number | null; week: number | null } | null {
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

export function keyModels(models: ApiModels): (readonly [string, string])[] {
  const seen = new Set<string>();
  return MODEL_ALIASES.flatMap((alias) => {
    const name = models[alias];
    if (!name || seen.has(name)) return [];
    seen.add(name);
    return [[alias, name] as const];
  });
}

function spentText(account: AccountInfo) {
  const budget = account.api?.budget;
  return t.common.accounts.spent(formatDollars(account.spent ?? 0), budget ? formatDollars(budget) : null);
}

function usageText(account: AccountInfo) {
  if (account.api) return spentText(account);
  const usage = usageOf(account);
  return usage ? t.common.accounts.usage(usage.fiveHour, usage.week) : t.common.accounts.noUsage;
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

export function AccountSwitcher() {
  const chosen = useDefaultAccount();
  const store = useSessions.getState;
  return <AccountMenu value={chosen} onChange={(id) => store().setPreferences({ defaultAccount: id })} />;
}

const storedOf = (id: string) => (id === MAIN_ACCOUNT ? 'main' : id);
const idOf = (stored: string) => (stored === 'main' ? MAIN_ACCOUNT : stored);

export function AccountMenu({ value, onChange, compact = false, field = false, inherit, allowed, heading = t.common.accounts.heading, label = t.common.accounts.button }: {
  value: string; onChange: (id: string) => void; compact?: boolean; field?: boolean; inherit?: string; allowed?: (account: AccountInfo) => boolean;
  heading?: string; label?: (name: string) => string;
}) {
  const accounts = defaultFirst(useSessions((s) => s.accounts), useDefaultAccount());
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open && field, box, menu);
  if (accounts.length < 2) return null;
  const inherited = inherit !== undefined && value === '';
  const current = inherited ? null : accounts.find((account) => account.id === (inherit === undefined ? value : idOf(value))) ?? accounts[0]!;
  const words = t.common.accounts;
  const store = useSessions.getState;
  const shown = current ? accountName(current) : inherit!;
  const choose = (id: string) => { onChange(inherit === undefined ? id : storedOf(id)); setOpen(false); };
  return (
    <div className="cp-account" data-compact={compact || undefined} data-field={field || undefined} ref={box}>
      <button type="button" className="cp-account__trigger" aria-expanded={open} aria-haspopup="menu" aria-label={label(shown)} title={label(shown)} onClick={() => setOpen(!open)}>
        {current ? <AccountBadge account={current} /> : <span className="cp-account__badge" data-inherit aria-hidden="true" />}
        {!compact && <span className="cp-account__name">{shown}</span>}
        <ChevronDownIcon />
      </button>
      {open && (
        <div className="cp-account__menu" role="menu" aria-label={heading} ref={menu} popover={field ? 'manual' : undefined}>
          <p className="cp-account__heading">{heading}</p>
          {inherit !== undefined && (
            <button type="button" role="menuitemradio" aria-checked={inherited} className="cp-account__item" onClick={() => { onChange(''); setOpen(false); }}>
              <span className="cp-account__badge" data-inherit aria-hidden="true" />
              <span className="cp-account__text"><span className="cp-account__title">{inherit}</span></span>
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
              {account.quota && <MainRing quota={account.quota} />}
            </button>
          ))}
          <div className="cp-account__separator" />
          <button type="button" className="cp-account__link" onClick={() => { setOpen(false); store().openSettings(true, 'accounts'); }}>{words.manage}</button>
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
    const id = session.account ?? MAIN_ACCOUNT;
    all[id] = (all[id] ?? 0) + 1;
    return all;
  }, {}), [sessions]);
  const chosen = useDefaultAccount();
  const fallback = useSessions((s) => s.preferences.accountFallback);
  const automata = useSessions((s) => s.preferences.automataAccount);
  const [dialog, setDialog] = useState<{ account?: AccountInfo } | null>(null);
  const [removing, setRemoving] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<{ id: string; name: string } | null>(null);
  const words = t.common.accounts;
  const store = useSessions.getState;
  const rename = () => {
    if (!renaming) return;
    const trimmed = renaming.name.trim();
    if (trimmed || renaming.id === MAIN_ACCOUNT) store().renameAccount(renaming.id, trimmed);
    setRenaming(null);
  };
  return (
    <section className="cp-prefs__group cp-accounts" aria-label={t.settings.prefs.sections.accounts}>
      <div className="cp-prefs__card">
        {defaultFirst(accounts, chosen).map((account) => (
          <div key={account.id} className="cp-prefs__row cp-accounts__row" data-default={account.id === chosen || undefined}>
            <AccountBadge account={account} />
            <div className="cp-prefs__row-text">
              {renaming?.id === account.id ? (
                <form className="cp-accounts__rename" onSubmit={(event) => { event.preventDefault(); rename(); }}>
                  <input
                    value={renaming.name} maxLength={40} aria-label={words.name} placeholder={account.id === MAIN_ACCOUNT ? words.main : words.namePlaceholder} autoFocus
                    onChange={(event) => setRenaming({ id: account.id, name: event.target.value })} onBlur={rename}
                    onKeyDown={(event) => { if (event.key === 'Escape') { event.stopPropagation(); setRenaming(null); } }}
                  />
                </form>
              ) : (
                <span className="cp-prefs__row-title">
                  {accountName(account)}{account.api ? accountName(account) !== words.providers[account.api.provider] && <span className="cp-accounts__plan">{words.providers[account.api.provider]}</span> : account.plan && <span className="cp-accounts__plan">{account.plan}</span>}
                  <button type="button" className="cp-icon-button cp-accounts__rename-button" aria-label={`${words.rename} ${accountName(account)}`} title={words.rename} onClick={() => setRenaming({ id: account.id, name: account.name })}><PencilIcon /></button>
                </span>
              )}
              <span className="cp-prefs__row-hint">
                {account.api ? [account.loggedIn ? words.kinds.api : words.noKey, words.sessions(counts[account.id] ?? 0), spentText(account)].join(' · ') : account.busy === 'login' ? words.signingIn : account.loggedIn ? [account.email, words.sessions(counts[account.id] ?? 0), usageText(account)].filter(Boolean).join(' · ') : words.signedOut}
              </span>
              {account.failed && <span className="cp-accounts__failed" role="status">{account.failed}</span>}
            </div>
            <div className="cp-prefs__row-control cp-accounts__actions">
              {account.id === MAIN_ACCOUNT && <AccountAction />}
              {account.loggedIn && (account.id === chosen
                ? <span className="cp-accounts__default"><CheckIcon />{words.isDefault}</span>
                : <button type="button" className="cp-button" data-size="small" onClick={() => store().setPreferences({ defaultAccount: account.id })}>{words.makeDefault}</button>)}
              {account.api && <button type="button" className="cp-button" data-size="small" onClick={() => setDialog({ account })}>{words.edit}</button>}
              {account.id !== MAIN_ACCOUNT && !account.api && !account.loggedIn && (
                <button type="button" className="cp-button" data-size="small" disabled={!!account.busy} aria-busy={account.busy === 'login' || undefined} onClick={() => store().accountLogin(account.id)}>
                  {account.busy === 'login' && <RefreshIcon />}{words.login}
                </button>
              )}
              {account.id !== MAIN_ACCOUNT && (removing === account.id
                ? <button type="button" className="cp-button" data-size="small" data-variant="danger" onClick={() => { setRemoving(null); store().removeAccount(account.id); }}>{words.confirmRemove}</button>
                : <button type="button" className="cp-icon-button" aria-label={`${words.remove} ${accountName(account)}`} title={words.remove} disabled={!!account.busy} onClick={() => setRemoving(account.id)}><RemoveIcon /></button>)}
            </div>
            {accountMoved(account) && (
              <div className="cp-accounts__moved" role="alert">
                <span>{words.moved(account.pinnedEmail ?? '', account.email ?? '')}</span>
                <button type="button" className="cp-button" data-size="small" onClick={() => store().confirmAccount(account.id)}>{words.confirmMoved}</button>
              </div>
            )}
          </div>
        ))}
        <button type="button" className="cp-accounts__add" onClick={() => setDialog({})}><PlusIcon />{words.add}</button>
      </div>
      {dialog && <AccountDialog account={dialog.account} onClose={() => setDialog(null)} />}
      {accounts.length > 1 && (
        <div className="cp-prefs__card">
          <Row id="accountFallback" icon={<RefreshIcon />} title={words.fallback} hint={words.fallbackHint}>
            <Switch checked={fallback} label={words.fallback} onChange={(checked) => store().setPreferences({ accountFallback: checked })} />
          </Row>
          <Row id="automataAccount" icon={<AutomatonIcon />} title={words.automata} hint={words.automataHint}>
            <AccountMenu field value={automata} inherit={words.automataDefault} heading={words.automata} label={(name) => `${words.automata}: ${name}`} onChange={(id) => store().setPreferences({ automataAccount: id })} />
          </Row>
        </div>
      )}
    </section>
  );
}

