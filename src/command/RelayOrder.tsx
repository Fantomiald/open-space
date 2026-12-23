import { accountRelay, isWorkerCli, type Relay, relayAccount, relayList, savedRelays } from '../../shared/providers.ts';
import { type AccountInfo, agentOn, needsSignIn } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { agentDefault, movedRelay } from '../state/agent-accounts.ts';
import { agentName } from '../state/agent-name.ts';
import { useSessions } from '../state/sessions.ts';
import { AccountBadge, accountName, useDefaultAccount } from './Accounts.tsx';
import { AgentBadge } from './AgentBadge.tsx';
import { ChevronDownIcon, ChevronUpIcon } from './Icons.tsx';
import { Switch } from './Switch.tsx';

export function RelayOrder() {
  const preferences = useSessions((s) => s.preferences);
  const status = useSessions((s) => s.workerStatus);
  const accounts = useSessions((s) => s.accounts);
  const claudeFound = useSessions((s) => s.claude?.found !== false);
  const chosen = useDefaultAccount();
  const words = t.common.accounts;
  const first: Relay = agentDefault(preferences, status) ?? accountRelay(chosen);
  const saved = savedRelays(preferences);
  const list = relayList(saved, accounts.map((account) => ({ id: account.id, paid: !!account.api })), first);
  const accountOf = (relay: Relay) => accounts.find((account) => account.id === relayAccount(relay));
  const visible = (relay: Relay) => (isWorkerCli(relay) ? !!status[relay] && agentOn(relay, preferences) : claudeFound && !!accountOf(relay));
  const shown = list.filter((relay) => relay !== first && visible(relay));
  const unused = accounts.filter((account) => account.api && claudeFound && !list.includes(accountRelay(account.id))).map((account) => accountRelay(account.id));
  if (!shown.length && !unused.length) return null;

  const save = (order: Relay[]) => useSessions.getState().setPreferences({ providerFallbackOrder: order.filter((each) => each !== first || !accountOf(first)?.api || saved.includes(first)) });
  const accountHint = (account: AccountInfo, used: boolean) => {
    if (needsSignIn(account)) return words.agents.relaySignedOut;
    if (account.api) return used ? words.agents.relayPaid : words.agents.relayPaidOff;
    return preferences.accountFallback ? words.agents.relayReady : words.agents.relayAccountsOff;
  };
  const row = (relay: Relay, used: boolean) => {
    const account = accountOf(relay);
    const agent = isWorkerCli(relay) ? relay : null;
    const name = agent ? agentName(agent, preferences) : account ? accountName(account) : '';
    const missing = agent ? status[agent] !== 'ready' : !account || needsSignIn(account);
    const hint = relay === first ? words.agents.relayFirst : account ? accountHint(account, used) : missing ? words.agents.relaySignedOut : words.agents.relayReady;
    const index = shown.indexOf(relay);
    return (
      <div key={relay} className="cp-prefs__row cp-accounts__row cp-accounts__relay" data-missing={missing || undefined}>
        {agent ? <AgentBadge cli={agent} missing={missing} /> : account && <AccountBadge account={account} />}
        <div className="cp-prefs__row-text">
          <span className="cp-prefs__row-title">{name}{relay === first && <span className="cp-accounts__tag">{words.isDefault}</span>}</span>
          <span className="cp-prefs__row-hint">{hint}</span>
        </div>
        {relay !== first && (
          <span className="cp-accounts__moves">
            {account?.api && <Switch checked={used} label={words.agents.relayUse(name)} onChange={(on) => save(on ? [...list, relay] : list.filter((each) => each !== relay))} />}
            {used && (
              <>
                <button type="button" className="cp-icon-button" aria-label={`${words.agents.moveUp}: ${name}`} title={words.agents.moveUp} disabled={index === 0} onClick={() => save(movedRelay(list, shown, relay, -1))}><ChevronUpIcon /></button>
                <button type="button" className="cp-icon-button" aria-label={`${words.agents.moveDown}: ${name}`} title={words.agents.moveDown} disabled={index === shown.length - 1} onClick={() => save(movedRelay(list, shown, relay, 1))}><ChevronDownIcon /></button>
              </>
            )}
          </span>
        )}
      </div>
    );
  };
  return (
    <section className="cp-prefs__group" id="setting-providerFallbackOrder" aria-label={words.agents.relays}>
      <h4 className="cp-prefs__group-title">{words.agents.relays}</h4>
      <div className="cp-prefs__card">
        {visible(first) && row(first, true)}
        {shown.map((relay) => row(relay, true))}
        {unused.map((relay) => row(relay, false))}
      </div>
    </section>
  );
}
