import type { TeamPost } from '../../shared/teams.ts';
import { t } from '../i18n/index.ts';
import { apart, brief } from './elements.ts';
import type { ThreadEntry } from './feed.ts';

export interface ThreadMessage { id: number; author: string; mine: boolean; text: string }

export function entryMessage(entry: ThreadEntry, speaker: string): ThreadMessage | null {
  switch (entry.kind) {
    case 'user': return { id: entry.id, author: t.session.feed.you, mine: true, text: apart(entry.text).words };
    case 'assistant': return { id: entry.id, author: entry.author ?? speaker, mine: false, text: entry.text };
    case 'peer': return { id: entry.id, author: entry.subagent?.name ?? entry.from, mine: false, text: entry.text };
    case 'files': return { id: entry.id, author: entry.author ?? speaker, mine: false, text: entry.caption };
    case 'artifact': return { id: entry.id, author: entry.author ?? speaker, mine: false, text: `[${entry.title || entry.url}](${entry.url})` };
    default: return null;
  }
}

export const isSpoken = (post: TeamPost) => post.kind === 'say' || post.kind === 'message' || post.kind === 'user' || (post.kind === 'sentBack' && !!post.text);
export const isOwnPost = (post: TeamPost) => post.kind === 'user' || (post.kind === 'sentBack' && !post.from);

export function postMessage(post: TeamPost, nameOf: (id: string) => string, self: string): ThreadMessage | null {
  if (!isSpoken(post)) return null;
  const mine = isOwnPost(post);
  const to = post.kind === 'sentBack' && post.members?.[0] ? `@${nameOf(post.members[0])} ` : '';
  return { id: post.id, author: mine ? self : nameOf(post.from ?? ''), mine, text: post.text ? `${to}${mine ? brief(post.text) : post.text}` : post.page ? `[${post.page.title || post.page.url}](${post.page.url})` : '' };
}

export const messageMark = (message: ThreadMessage | null) => (message ? { 'data-message': message.id, 'data-author': message.author } : {});
