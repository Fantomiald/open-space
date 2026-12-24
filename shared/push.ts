// Web Push to the linked phones (server/src/devices/push/ sends, src/pwa/sw.ts shows): how much a notification says on a locked
// screen (Preferences.pushDetail), and what the server's encrypted message carries to the phone's service worker.
import type { AttentionKind } from './protocol.ts';

/** discreet: "a session needs you", no name; name: the session's name and what it waits for; full: also the tool and a short summary. */
export const PUSH_DETAILS = ['discreet', 'name', 'full'] as const;
export type PushDetail = (typeof PUSH_DETAILS)[number];
/** A settings file from before Web Push has none: the session's name, nothing of what it does. */
export const DEFAULT_PUSH_DETAIL: PushDetail = 'name';
export const isPushDetail = (value: unknown): value is PushDetail => PUSH_DETAILS.some((detail) => detail === value);

/** The words of the notification's buttons and of the one that follows a refusal, in the user's language (the server's). */
export interface PushLabels { allow: string; deny: string; denied: string }

/**
 * What a notification carries, encrypted for the phone (RFC 8291): its words, the session it is about (its tag: a newer
 * one replaces it), why, and for a permission the request "Refuser" answers. Nothing else: the worker shows it as is.
 */
export interface PushPayload { title: string; body: string; sessionId: string; kind: AttentionKind; requestId?: string; labels: PushLabels }

const KINDS: readonly AttentionKind[] = ['permission', 'question', 'finished', 'error'];
const text = (value: unknown, max: number): value is string => typeof value === 'string' && value.length <= max;
/** A session's or a permission request's id, as the worker and the server's endpoints read it. */
export const ID_PATTERN = /^[\w-]{1,100}$/;

/** The payload as the worker reads it (it came from our server, encrypted, but is read like any input); null when it is not one. */
export function parsePushPayload(raw: unknown): PushPayload | null {
  if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) return null;
  const { title, body, sessionId, kind, requestId, labels } = raw as Record<string, unknown>;
  if (!text(title, 200) || !text(body, 400) || typeof sessionId !== 'string' || !ID_PATTERN.test(sessionId) || !KINDS.includes(kind as AttentionKind)) return null;
  if (requestId !== undefined && (typeof requestId !== 'string' || !ID_PATTERN.test(requestId))) return null;
  if (typeof labels !== 'object' || labels === null) return null;
  const { allow, deny, denied } = labels as Record<string, unknown>;
  if (!text(allow, 40) || !text(deny, 40) || !text(denied, 200)) return null;
  return { title, body, sessionId, kind: kind as AttentionKind, ...(requestId ? { requestId } : {}), labels: { allow, deny, denied } };
}
