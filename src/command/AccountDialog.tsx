import { useState } from 'react';
import { createPortal } from 'react-dom';
import { API_PROVIDERS, isFreeApi, isLocalApi, MODEL_ALIASES, PRESETS, parseAccountApi, runsClaude, type ApiModels, type ApiProvider } from '../../shared/api-accounts.ts';
import type { AccountInfo, WorkerCli } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { ChevronDownIcon, ClaudeIcon, KeyIcon, PROVIDER_ICONS } from './Icons.tsx';
import { Modal } from './Modal.tsx';
import { AgentGrid, AgentOfferPage, AgentSearch, OwnAgentForm } from './AgentCatalog.tsx';

function ProviderMark({ provider }: { provider: ApiProvider }) {
  const Mark = PROVIDER_ICONS[provider];
  return <span className="cp-accounts__monogram" data-provider={provider} aria-hidden="true"><Mark /></span>;
}

type Step = { kind: null } | { kind: 'subscription' } | { kind: 'agent'; cli: WorkerCli } | { kind: 'own' } | { kind: 'api'; provider: ApiProvider | null };

export function AccountDialog({ account, onClose }: { account?: AccountInfo; onClose: () => void }) {
  const words = t.common.accounts;
  const [step, setStep] = useState<Step>(account?.api ? { kind: 'api', provider: account.api.provider } : { kind: null });
  const [query, setQuery] = useState('');
  const title = account ? words.editTitle(account.name || words.main) : words.addTitle;
  const back = account ? undefined : () => setStep(step.kind === 'api' && step.provider ? { kind: 'api', provider: null } : { kind: null });
  return createPortal(
    <Modal title={title} onClose={onClose}>
      {step.kind === null && (
        <div className="cp-adder">
          <AgentSearch query={query} onChange={setQuery} />
          {!query.trim() && (
            <section className="cp-adder__group" aria-label={words.claude}>
              <h3>{words.claude}</h3>
              <div className="cp-choices">
                <button type="button" className="cp-choice" onClick={() => setStep({ kind: 'subscription' })}>
                  <span className="cp-accounts__claude"><ClaudeIcon /></span><strong>{words.kinds.subscription}</strong><span>{words.kindsText.subscription}</span>
                </button>
                <button type="button" className="cp-choice" onClick={() => setStep({ kind: 'api', provider: null })}>
                  <KeyIcon /><strong>{words.kinds.api}</strong><span>{words.kindsText.api}</span>
                </button>
              </div>
            </section>
          )}
          <section className="cp-adder__group" aria-label={words.agents.others}>
            <h3>{words.agents.others}</h3>
            <AgentGrid query={query} onPick={(cli) => setStep({ kind: 'agent', cli })} onOwn={() => setStep({ kind: 'own' })} />
          </section>
        </div>
      )}
      {step.kind === 'subscription' && <SubscriptionForm onBack={back} onDone={onClose} />}
      {step.kind === 'agent' && <AgentOfferPage cli={step.cli} onBack={() => setStep({ kind: null })} onDone={onClose} />}
      {step.kind === 'own' && <OwnAgentForm onBack={() => setStep({ kind: null })} onDone={onClose} />}
      {step.kind === 'api' && !step.provider && (
        <div className="cp-choices cp-accounts__providers">
          {API_PROVIDERS.map((provider) => (
            <button key={provider} type="button" className="cp-choice" onClick={() => setStep({ kind: 'api', provider })}>
              <ProviderMark provider={provider} />
              <strong>{words.providers[provider]}</strong><span>{words.providersText[provider]}</span>
            </button>
          ))}
        </div>
      )}
      {step.kind === 'api' && step.provider && <ApiForm provider={step.provider} account={account} onBack={back} onDone={onClose} />}
      {step.kind === 'api' && !step.provider && (
        <div className="cp-form__actions">
          <button type="button" className="cp-button" data-variant="quiet" onClick={back}>{words.back}</button>
        </div>
      )}
    </Modal>,
    document.body,
  );
}

function SubscriptionForm({ onBack, onDone }: { onBack?: () => void; onDone: () => void }) {
  const words = t.common.accounts;
  const [name, setName] = useState('');
  const submit = () => {
    if (!name.trim()) return;
    useSessions.getState().addAccount(name.trim());
    onDone();
  };
  return (
    <form className="cp-form" onSubmit={(event) => { event.preventDefault(); submit(); }}>
      <label>
        {words.name}
        <input value={name} maxLength={40} placeholder={words.namePlaceholder} onChange={(event) => setName(event.target.value)} autoFocus />
      </label>
      <p className="cp-muted cp-accounts__note">{words.addHint}</p>
      <div className="cp-form__actions">
        {onBack && <button type="button" className="cp-button" data-variant="quiet" onClick={onBack}>{words.back}</button>}
        <button type="submit" className="cp-button" data-variant="primary" disabled={!name.trim()}>{words.login}</button>
      </div>
    </form>
  );
}

function ApiForm({ provider, account, onBack, onDone }: { provider: ApiProvider; account?: AccountInfo; onBack?: () => void; onDone: () => void }) {
  const words = t.common.accounts;
  const own = account?.api;
  const [name, setName] = useState(account?.name ?? '');
  const [key, setKey] = useState('');
  const [url, setUrl] = useState(own?.url ?? '');
  const [region, setRegion] = useState(own?.region || 'us-east-1');
  const [models, setModels] = useState<ApiModels>(own?.models ?? PRESETS[provider].models);
  const [budget, setBudget] = useState(own?.budget ? String(own.budget) : '');
  const api = parseAccountApi({ provider, url, region, models, budget });
  const local = isLocalApi({ provider, url });
  const free = isFreeApi({ provider });
  const ready = !('error' in api) && (!!account || !!key.trim() || local);
  const ownModels = !runsClaude({ provider, url, region, models, budget: 0 });
  const submit = () => {
    if (!ready || 'error' in api) return;
    const store = useSessions.getState();
    if (account) store.updateApiAccount(account.id, api, key.trim());
    else store.addApiAccount(name.trim() || words.providers[provider], api, key.trim());
    onDone();
  };
  return (
    <form className="cp-form cp-accounts__form" onSubmit={(event) => { event.preventDefault(); submit(); }}>
      {!account && (
        <div className="cp-accounts__chosen">
          <ProviderMark provider={provider} />
          <span><strong>{words.providers[provider]}</strong><span className="cp-muted">{words.providersText[provider]}</span></span>
        </div>
      )}
      {!account && (
        <label>
          {words.name}
          <input value={name} maxLength={40} placeholder={words.providers[provider]} onChange={(event) => setName(event.target.value)} />
        </label>
      )}
      {!PRESETS[provider].token && (
        <label>
          {provider === 'bedrock' ? words.keyBedrock : words.key}
          <input type="password" autoComplete="off" value={key} maxLength={400} placeholder={account ? words.keyKept : local ? words.keyOptional : words.keyWhere[provider]} onChange={(event) => setKey(event.target.value)} autoFocus={!account} />
        </label>
      )}
      {provider === 'custom' && (
        <label>
          {words.url}
          <input type="url" value={url} placeholder="https://" onChange={(event) => setUrl(event.target.value)} />
        </label>
      )}
      {!free && (
        <label>
          {words.budget}
          <span className="cp-accounts__money">
            <input type="number" min={0} step="any" inputMode="decimal" value={budget} placeholder={words.budgetNone} onChange={(event) => setBudget(event.target.value)} />
            <span aria-hidden="true">$</span>
          </span>
          <span className="cp-muted cp-accounts__note">{words.budgetHint}</span>
        </label>
      )}
      <details className="cp-accounts__more" open={provider === 'custom' || !!PRESETS[provider].token || undefined}>
        <summary><ChevronDownIcon />{ownModels ? words.models : words.modelsOptional}</summary>
        <div className="cp-accounts__models">
          {MODEL_ALIASES.map((alias) => (
            <label key={alias}>
              {alias[0]!.toUpperCase() + alias.slice(1)}
              <input value={models[alias]} placeholder={free ? words.modelLocal : words.modelDefault} spellCheck={false} onChange={(event) => setModels({ ...models, [alias]: event.target.value })} />
            </label>
          ))}
        </div>
        <span className="cp-muted cp-accounts__note">{words.modelsHint}</span>
        {provider === 'bedrock' && (
          <label>
            {words.region}
            <input value={region} spellCheck={false} onChange={(event) => setRegion(event.target.value)} />
          </label>
        )}
      </details>
      <p className="cp-muted cp-accounts__note">{free ? words.localHint : words.apiHint}</p>
      <div className="cp-form__actions">
        {onBack && <button type="button" className="cp-button" data-variant="quiet" onClick={onBack}>{words.back}</button>}
        <button type="submit" className="cp-button" data-variant="primary" disabled={!ready}>{account ? words.save : words.addApi}</button>
      </div>
    </form>
  );
}
