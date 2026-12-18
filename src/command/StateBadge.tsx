import { providerName, type SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import type { AttentionKind } from '../state/queue.ts';
import { stateLabel, toneOf } from '../state/labels.ts';
import { useSessions } from '../state/sessions.ts';

/** The agent a session runs on instead of Claude (Codex, Gemini): nothing while it is on Claude. */
export function ProviderChip({ session }: { session: SessionInfo }) {
  const preferences = useSessions((s) => s.preferences);
  if (!session.provider) return null;
  const name = providerName(session.provider, preferences);
  return <span className="cp-tag cp-provider" data-provider={session.provider} title={t.composer.composer.onProvider(name)}><span className="cp-provider__name">{name}</span></span>;
}

export function StateBadge({ session, kind }: { session: SessionInfo; kind: AttentionKind | null }) {
  const label = stateLabel(session, kind);
  return <span className="cp-badge" data-tone={toneOf(session, kind)} title={label}><span className="cp-badge__label">{label}</span></span>;
}
