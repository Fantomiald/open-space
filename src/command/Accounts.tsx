// The Claude accounts: the header's switch of the account new sessions start on, and Settings > Accounts, where they
// are added (signed in in the browser), made the default, signed in again or removed (server/accounts.ts).
import { useCallback, useMemo, useRef, useState } from 'react';
import { API_PROVIDERS, MODEL_ALIASES, PRESETS, parseAccountApi, type AccountApi, type ApiModels, type ApiProvider } from '../../shared/api-accounts.ts';
import { MAIN_ACCOUNT, type AccountInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { formatDollars, liveQuota } from '../lib/format.ts';
import { useSessions } from '../state/sessions.ts';
import { AccountAction } from './AccountAction.tsx';
import { AutomatonIcon, CheckIcon, ChevronDownIcon, PencilIcon, PlusIcon, RefreshIcon, RemoveIcon } from './Icons.tsx';
import { Row } from './PrefsRow.tsx';
import { Ring } from './QuotaMeter.tsx';
import { Switch } from './Switch.tsx';
import { useDismiss } from './useDismiss.ts';

export const accountName = (account: Pick<AccountInfo, 'name'>) => account.name || t.common.accounts.main;

const percent = (utilization: number) => Math.min(100, Math.max(0, Math.round(utilization * 100)));

/** Its five hours and fullest longer window, in percent; null before Claude Code sent any. */
function usageOf(account: AccountInfo): { fiveHour: number; week: number | null } | null {
  if (!account.quota) return null;
  const quota = liveQuota(account.quota, Date.now());
  const longer = quota.windows.filter((window) => window.name !== 'five_hour').reduce((most, window) => Math.max(most, window.utilization), -1);
  return { fiveHour: percent(quota.fiveHour), week: longer < 0 ? null : percent(longer) };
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
  return <span className="cp-account__badge" data-main={account.id === MAIN_ACCOUNT || undefined} aria-hidden="true">{(account.name || account.email || accountName(account)).slice(0, 1).toUpperCase()}</span>;
}

export function AccountSwitcher() {
  const chosen = useDefaultAccount();
  const store = useSessions.getState;
  return <AccountMenu value={chosen} onChange={(id) => store().setPreferences({ defaultAccount: id })} />;
}

export function AccountMenu({ value, onChange, compact = false, heading = t.common.accounts.heading, label = t.common.accounts.button }: { value: string; onChange: (id: string) => void; compact?: boolean; heading?: string; label?: (name: string) => string }) {
  const accounts = useSessions((s) => s.accounts);
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  if (accounts.length < 2) return null;
  const current = accounts.find((account) => account.id === value) ?? accounts[0]!;
  const words = t.common.accounts;
  const store = useSessions.getState;
  const choose = (id: string) => { onChange(id); setOpen(false); };
  return (
    <div className="cp-account" data-compact={compact || undefined} ref={box}>
      <button type="button" className="cp-account__trigger" aria-expanded={open} aria-haspopup="menu" aria-label={label(accountName(current))} title={label(accountName(current))} onClick={() => setOpen(!open)}>
        <AccountBadge account={current} />
        {!compact && <span className="cp-account__name">{accountName(current)}</span>}
        <ChevronDownIcon />
      </button>
      {open && (
        <div className="cp-account__menu" role="menu" aria-label={heading}>
          <p className="cp-account__heading">{heading}</p>
          {accounts.map((account) => (
            <button
              key={account.id} type="button" role="menuitemradio" aria-checked={account.id === current.id} className="cp-account__item"
              disabled={!account.loggedIn} onClick={() => choose(account.id)}
            >
              <AccountBadge account={account} />
              <span className="cp-account__text">
                <span className="cp-account__title">{accountName(account)}</span>
                <span className="cp-account__meta">{account.api ? [words.providers[account.api.provider], spentText(account)].join(' · ') : account.loggedIn ? [account.plan, account.email].filter(Boolean).join(' · ') : words.signedOut}</span>
              </span>
              {account.quota && <Ring name="five_hour" utilization={liveQuota(account.quota, Date.now()).fiveHour} />}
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
  const [adding, setAdding] = useState<'subscription' | 'api' | null>(null);
  const [editing, setEditing] = useState<string | null>(null);
  const [name, setName] = useState('');
  const [removing, setRemoving] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<{ id: string; name: string } | null>(null);
  const words = t.common.accounts;
  const store = useSessions.getState;
  const add = () => {
    if (!name.trim()) return;
    store().addAccount(name.trim());
    setName('');
    setAdding(null);
  };
  const rename = () => {
    if (!renaming) return;
    const trimmed = renaming.name.trim();
    if (trimmed || renaming.id === MAIN_ACCOUNT) store().renameAccount(renaming.id, trimmed);
    setRenaming(null);
  };
  return (
    <section className="cp-prefs__group cp-accounts" aria-label={t.settings.prefs.sections.accounts}>
      <div className="cp-prefs__card">
        {accounts.map((account) => (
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
                  {accountName(account)}{account.api ? <span className="cp-accounts__plan">{words.providers[account.api.provider]}</span> : account.plan && <span className="cp-accounts__plan">{account.plan}</span>}
                  <button type="button" className="cp-icon-button cp-accounts__rename-button" aria-label={`${words.rename} ${accountName(account)}`} title={words.rename} onClick={() => setRenaming({ id: account.id, name: account.name })}><PencilIcon /></button>
                </span>
              )}
              <span className="cp-prefs__row-hint">
                {account.api && !account.loggedIn ? words.noKey : account.busy === 'login' ? words.signingIn : account.loggedIn ? [account.email, words.sessions(counts[account.id] ?? 0), usageText(account)].filter(Boolean).join(' · ') : words.signedOut}
              </span>
              {account.failed && <span className="cp-accounts__failed" role="status">{account.failed}</span>}
            </div>
            <div className="cp-prefs__row-control cp-accounts__actions">
              {account.id === MAIN_ACCOUNT && <AccountAction />}
              {account.loggedIn && (account.id === chosen
                ? <span className="cp-accounts__default"><CheckIcon />{words.isDefault}</span>
                : <button type="button" className="cp-button" data-size="small" onClick={() => store().setPreferences({ defaultAccount: account.id })}>{words.makeDefault}</button>)}
              {account.api && <button type="button" className="cp-button" data-size="small" onClick={() => setEditing(editing === account.id ? null : account.id)}>{words.edit}</button>}
              {account.id !== MAIN_ACCOUNT && !account.api && !account.loggedIn && (
                <button type="button" className="cp-button" data-size="small" disabled={!!account.busy} aria-busy={account.busy === 'login' || undefined} onClick={() => store().accountLogin(account.id)}>
                  {account.busy === 'login' && <RefreshIcon />}{words.login}
                </button>
              )}
              {account.id !== MAIN_ACCOUNT && (removing === account.id
                ? <button type="button" className="cp-button" data-size="small" data-variant="danger" onClick={() => { setRemoving(null); store().removeAccount(account.id); }}>{words.confirmRemove}</button>
                : <button type="button" className="cp-icon-button" aria-label={`${words.remove} ${accountName(account)}`} title={words.remove} disabled={!!account.busy} onClick={() => setRemoving(account.id)}><RemoveIcon /></button>)}
            </div>
          </div>
        ))}
        {editing && accounts.some((account) => account.id === editing && account.api) && (
          <ApiAccountForm key={editing} account={accounts.find((account) => account.id === editing)} onDone={() => setEditing(null)} />
        )}
        {adding && (
          <div className="cp-accounts__kind">
            <span id="account-kind">{words.kind}</span>
            <div className="cp-segmented" role="group" aria-labelledby="account-kind">
              <button type="button" aria-pressed={adding === 'subscription'} onClick={() => setAdding('subscription')}>{words.kinds.subscription}</button>
              <button type="button" aria-pressed={adding === 'api'} onClick={() => setAdding('api')}>{words.kinds.api}</button>
            </div>
          </div>
        )}
        {adding === 'api' ? <ApiAccountForm onDone={() => setAdding(null)} /> : adding ? (
          <form className="cp-accounts__add-form" onSubmit={(event) => { event.preventDefault(); add(); }}>
            <label className="cp-popover-field">
              <span>{words.name}</span>
              <input id="account-name" value={name} maxLength={40} placeholder={words.namePlaceholder} onChange={(event) => setName(event.target.value)} autoFocus />
            </label>
            <p className="cp-prefs__row-hint">{words.addHint}</p>
            <div className="cp-accounts__form-actions">
              <button type="button" className="cp-button" data-size="small" onClick={() => setAdding(null)}>{words.cancel}</button>
              <button type="submit" className="cp-button" data-size="small" data-variant="primary" disabled={!name.trim()}>{words.login}</button>
            </div>
          </form>
        ) : (
          <button type="button" className="cp-accounts__add" onClick={() => setAdding('subscription')}><PlusIcon />{words.add}</button>
        )}
      </div>
      {accounts.length > 1 && (
        <div className="cp-prefs__card">
          <Row id="accountFallback" icon={<RefreshIcon />} title={words.fallback} hint={words.fallbackHint}>
            <Switch checked={fallback} label={words.fallback} onChange={(checked) => store().setPreferences({ accountFallback: checked })} />
          </Row>
          <Row id="automataAccount" icon={<AutomatonIcon />} title={words.automata} hint={words.automataHint}>
            <select value={automata} aria-label={words.automata} onChange={(event) => store().setPreferences({ automataAccount: event.target.value })}>
              <option value="">{words.automataDefault}</option>
              {accounts.map((account) => <option key={account.id} value={account.id || 'main'} disabled={!account.loggedIn}>{accountName(account)}</option>)}
            </select>
          </Row>
        </div>
      )}
    </section>
  );
}

function ApiAccountForm({ account, onDone }: { account?: AccountInfo; onDone: () => void }) {
  const words = t.common.accounts;
  const store = useSessions.getState;
  const own = account?.api;
  const [provider, setProvider] = useState<ApiProvider>(own?.provider ?? 'deepseek');
  const [name, setName] = useState(account?.name ?? '');
  const [key, setKey] = useState('');
  const [url, setUrl] = useState(own?.url ?? '');
  const [region, setRegion] = useState(own?.region || 'us-east-1');
  const [models, setModels] = useState<ApiModels>(own?.models ?? PRESETS.deepseek.models);
  const [budget, setBudget] = useState(own?.budget ? String(own.budget) : '');
  const choose = (next: ApiProvider) => {
    setProvider(next);
    setModels(PRESETS[next].models);
  };
  const api = parseAccountApi({ provider, url, region, models, budget });
  const ready = !('error' in api) && (account ? true : !!key.trim());
  const submit = () => {
    if (!ready || 'error' in api) return;
    if (account) store().updateApiAccount(account.id, api as AccountApi, key.trim());
    else store().addApiAccount(name.trim() || words.providers[provider], api as AccountApi, key.trim());
    onDone();
  };
  return (
    <form className="cp-accounts__add-form" onSubmit={(event) => { event.preventDefault(); submit(); }}>
      {!account && (
        <label className="cp-popover-field">
          <span>{words.provider}</span>
          <select value={provider} onChange={(event) => choose(event.target.value as ApiProvider)}>
            {API_PROVIDERS.map((each) => <option key={each} value={each}>{words.providers[each]}</option>)}
          </select>
        </label>
      )}
      {!account && (
        <label className="cp-popover-field">
          <span>{words.name}</span>
          <input value={name} maxLength={40} placeholder={words.providers[provider]} onChange={(event) => setName(event.target.value)} autoFocus />
        </label>
      )}
      <label className="cp-popover-field">
        <span>{words.key}</span>
        <input type="password" autoComplete="off" value={key} maxLength={400} placeholder={account ? words.keyKept : ''} onChange={(event) => setKey(event.target.value)} />
      </label>
      {provider === 'custom' && (
        <label className="cp-popover-field">
          <span>{words.url}</span>
          <input type="url" value={url} placeholder="https://" onChange={(event) => setUrl(event.target.value)} />
        </label>
      )}
      {provider === 'bedrock' && (
        <label className="cp-popover-field">
          <span>{words.region}</span>
          <input value={region} onChange={(event) => setRegion(event.target.value)} />
        </label>
      )}
      <div className="cp-popover-field">
        <span>{words.models}</span>
        <div className="cp-accounts__models">
          {MODEL_ALIASES.map((alias) => (
            <label key={alias}>
              <span className="cp-muted">{alias[0]!.toUpperCase() + alias.slice(1)}</span>
              <input value={models[alias]} placeholder={alias} onChange={(event) => setModels({ ...models, [alias]: event.target.value })} />
            </label>
          ))}
        </div>
        <p className="cp-prefs__row-hint">{words.modelsHint}</p>
      </div>
      <label className="cp-popover-field">
        <span>{words.budget}</span>
        <input type="number" min={0} step="any" inputMode="decimal" value={budget} onChange={(event) => setBudget(event.target.value)} />
      </label>
      <p className="cp-prefs__row-hint">{words.budgetHint} {words.apiHint}</p>
      <div className="cp-accounts__form-actions">
        <button type="button" className="cp-button" data-size="small" onClick={onDone}>{words.cancel}</button>
        <button type="submit" className="cp-button" data-size="small" data-variant="primary" disabled={!ready}>{account ? words.save : words.addApi}</button>
      </div>
    </form>
  );
}
