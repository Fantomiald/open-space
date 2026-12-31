import { useState, type CSSProperties, type ReactNode } from 'react';
import type { Conversation } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { formatAge, homeRelative } from '../lib/format.ts';
import { AGENTS, type First, type Look, type LookTile, type Offer, OWN } from '../state/other-apps.ts';
import { AgentLogo, ProviderLogo } from './AgentBadge.tsx';
import { CheckIcon, ChevronDownIcon, ChevronRightIcon, CodeIcon, MinusIcon, SessionsIcon, TerminalIcon } from './Icons.tsx';
import { StylePreview } from './StylePicker.tsx';

const OWN_LOGOS = new Set(['orca', 't3code', 'vscode']);

function AppLogo({ id }: { id: string }) {
  if (id === AGENTS) return <TerminalIcon />;
  if (id === 'cursor') return <AgentLogo cli="acp-cursor" />;
  return OWN_LOGOS.has(id) ? <span className="cp-icon cp-agent-logo" style={{ '--mark': `url("/apps/${id}.svg")` } as CSSProperties} /> : <CodeIcon />;
}

function Tick({ name, on, some = false, onPress }: { name: string; on: boolean; some?: boolean; onPress: () => void }) {
  return <button type="button" role="checkbox" aria-checked={on || (some ? 'mixed' : false)} aria-label={name} className="cp-onb__box" onClick={onPress}>{some && !on ? <MinusIcon /> : <CheckIcon />}</button>;
}

interface OffersProps { offers: Offer[]; left: ReadonlySet<string>; onFlip: (keys: string[], on: boolean) => void }

export function Offers({ offers, left, onFlip }: OffersProps) {
  const [opened, setOpened] = useState<string | null>(null);
  return (
    <div className="cp-onb__card" data-roomy>
      {offers.map((offer) => <OfferLine key={offer.id} offer={offer} left={left} open={opened === offer.id} onOpen={() => setOpened(opened === offer.id ? null : offer.id)} onFlip={onFlip} />)}
    </div>
  );
}

function OfferLine({ offer, left, open, onOpen, onFlip }: { offer: Offer; open: boolean; onOpen: () => void } & Omit<OffersProps, 'offers'>) {
  const words = t.onboarding.apps;
  const taken = offer.parts.filter((part) => !left.has(part.key));
  const all = taken.length === offer.parts.length;
  return (
    <div className="cp-onb__offer" data-on={taken.length > 0 || undefined}>
      <div className="cp-onb__line">
        <Tick name={offer.name} on={all} some={taken.length > 0} onPress={() => onFlip(offer.parts.map((part) => part.key), !all)} />
        <span className="cp-onb__logo" aria-hidden="true"><AppLogo id={offer.id} /></span>
        <Names title={offer.name} hint={taken.map((part) => part.said).join(', ') || words.nothing} />
        {offer.parts.length > 1 && <button type="button" className="cp-onb__choose" aria-expanded={open} aria-label={`${words.choose}, ${offer.name}`} onClick={onOpen}>{words.choose}<ChevronDownIcon /></button>}
      </div>
      {open && offer.parts.map((part) => {
        const on = !left.has(part.key);
        return (
          <div key={part.key} className="cp-onb__part">
            <Tick name={`${words.parts[part.kind]}, ${offer.name}`} on={on} onPress={() => onFlip([part.key], !on)} />
            <span>{words.parts[part.kind]}</span>
            <small title={part.detail}>{part.detail}</small>
          </div>
        );
      })}
    </div>
  );
}

const Names = ({ title, hint }: { title: string; hint: string }) => <span className="cp-onb__names"><b>{title}</b><small>{hint}</small></span>;

export function Looks({ tiles, look, onPick }: { tiles: LookTile[]; look: Look; onPick: (look: Look) => void }) {
  return (
    <div className="cp-onb__looks" role="radiogroup" aria-label={t.onboarding.look.title}>
      {tiles.map(({ id, name, colors }) => (
        <button key={id} type="button" role="radio" aria-checked={look === id} className="cp-onb__look" onClick={() => onPick(id)}>
          <StylePreview {...(id === OWN ? { colors } : { builtIn: id })} />
          <span>{name}</span>
        </button>
      ))}
    </div>
  );
}

export function Starts({ conversations, onStart }: { conversations: Conversation[]; onStart: (first: First) => void }) {
  const words = t.onboarding.launch;
  return (
    <div className="cp-onb__card" data-roomy>
      {conversations.map((conversation) => (
        <StartLine
          key={conversation.id} logo={<ProviderLogo provider={conversation.provider ?? 'claude'} />} provider={conversation.provider ?? 'claude'} title={conversation.title}
          hint={`${homeRelative(conversation.cwd ?? '')} · ${formatAge(Date.now() - conversation.updatedAt)}`} onPress={() => onStart({ kind: 'resume', conversation })}
        />
      ))}
      {!conversations.length && <StartLine logo={<SessionsIcon />} title={words.tour} hint={words.tourHint} onPress={() => onStart({ kind: 'tour' })} />}
    </div>
  );
}

function StartLine({ logo, provider, title, hint, onPress }: { logo: ReactNode; provider?: string; title: string; hint: string; onPress: () => void }) {
  return (
    <button type="button" className="cp-onb__line" onClick={onPress}>
      <span className="cp-onb__logo" data-provider={provider} aria-hidden="true">{logo}</span>
      <Names title={title} hint={hint} />
      <ChevronRightIcon />
    </button>
  );
}
