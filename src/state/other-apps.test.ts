import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { Conversation, OtherApp } from '../../shared/protocol.ts';
import type { FoundServer } from '../../shared/tools.ts';
import { appTheme, firstOptions, lookTiles, lookWishes, offersOf, othersOf, OWN, resumable, takenRoots, takenServers } from './other-apps.ts';

const text = '{ "colors": { "editor.background": "#011627", "editor.foreground": "#d6deeb", }, }';
const apps: OtherApp[] = [
  { id: 'orca', name: 'Orca', projects: ['/Users/me/code/shop', '/Users/me/work/api', '/Users/me/notes'] },
  { id: 'cursor', name: 'Cursor', projects: [], theme: { name: 'Night Owl', text } },
];
const talk = (id: string, cwd: string, provider?: 'codex'): Conversation => ({ id, title: id, preview: '', updatedAt: 1, cwd, ...(provider ? { provider } : {}) });
const recent = [talk('away', '/Users/me/other'), talk('c1', '/Users/me/code/shop'), talk('c2', '/Users/me/code', 'codex')];
const server = (from: FoundServer['from'], name: string): FoundServer => ({ from, name, kind: 'local', tool: null });
const others = othersOf({ apps, conversations: { claude: 3, codex: 1 }, recent }, [server('claude', 'mail'), server('acp-cursor', 'tracker')]);
const none = new Set<string>();

describe('what the other apps hold', () => {
  it('offers each app that holds something, and the conversations', () => {
    assert.deepEqual(offersOf(others).map((offer) => [offer.id, offer.parts.map((part) => part.kind)]), [['orca', ['projects']], ['cursor', ['theme', 'servers']], ['agents', ['conversations']]]);
    assert.deepEqual(offersOf(othersOf(null, [server('claude', 'mail')])), []);
  });

  it('takes the folder that holds a project, never the whole home', () => {
    assert.deepEqual(takenRoots(others, none, [{ path: '/Users/me/code', projects: 3 }]), ['/Users/me/code', '/Users/me/work', '/Users/me/notes']);
    assert.deepEqual(takenRoots(others, new Set(['orca.projects']), []), []);
    const windows = othersOf({ apps: [{ id: 'orca', name: 'Orca', projects: ['C:\\Users\\me\\code\\shop', 'C:\\Users\\me\\notes'] }], conversations: { claude: 0, codex: 0 }, recent: [] }, []);
    assert.deepEqual(takenRoots(windows, none, []), ['C:\\Users\\me\\code', 'C:\\Users\\me\\notes']);
  });

  it('takes only the servers of the apps offered', () => {
    assert.deepEqual(takenServers(others, none).map((each) => each.name), ['tracker']);
    assert.deepEqual(takenServers(others, new Set(['cursor.servers'])), []);
  });

  it('shows the theme taken first, once, and saves it as a style', () => {
    const own = appTheme(others, none);
    const tiles = lookTiles(own);
    assert.deepEqual([tiles.length, tiles[0]!.id, tiles[0]!.name], [8, OWN, 'Night Owl']);
    const wishes = lookWishes(OWN, own);
    assert.deepEqual([wishes.windowStyle, wishes.customStyles![0]!.name, wishes.customStyles![0]!.colors.surface], ['custom', 'Night Owl', '#011627']);
    assert.equal(wishes.customStyles![0]!.id, wishes.customStyleId);
    assert.equal(appTheme(others, new Set(['cursor.theme'])), undefined);
    assert.deepEqual(lookWishes('light', own), { windowStyle: 'light' });
  });

  it('goes on only with a conversation of a ready agent, in a folder chosen', () => {
    assert.deepEqual(resumable(others, none, ['claude', 'codex'], ['/Users/me/code']).map((each) => each.id), ['c1', 'c2']);
    assert.deepEqual(resumable(others, none, ['claude'], ['/Users/me/code']).map((each) => each.id), ['c1']);
    assert.deepEqual(resumable(others, none, ['claude'], ['/Users/me/cod']), []);
    assert.deepEqual(resumable(others, new Set(['agents.conversations']), ['claude'], ['/Users/me/code']), []);
    const settings = { defaultFolder: '/Users/me/code', model: 'opus', permissionMode: 'auto' as const };
    assert.deepEqual(firstOptions({ kind: 'resume', conversation: recent[2]! }, settings), { cwd: '/Users/me/code', model: 'opus', permissionMode: 'auto', resumeId: 'c2', provider: 'codex' });
  });
});
