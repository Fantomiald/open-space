// A data folder of today, made up: its files, and what the tests that open it share.
import { createECDH, generateKeyPairSync } from 'node:crypto';
import { readdirSync } from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import type { TestContext } from 'node:test';

/**
 * The made-up data folder of a user (their OFFICE_DIR), by path: every kind of file the server keeps, older and broken
 * shapes among them. Nothing in it is real. The tests write it where they need it, each file through `filled`.
 */
export const FILES: Record<string, string> = {
  // when the user was last seen, and their last absence
  'absence.json': '{"activeAt":"{{ago 2d}}","absence":{"from":"{{ago 9d}}","to":"{{ago 8d}}"}}\n',
  // the keys of the accounts that use an API
  'account-keys.json': `{
  "router": { "API_KEY": "made-up-router-key" }
}
`,
  // the accounts: one added, one on a router, a gone one still named, fields of the future
  'accounts.json': `{
  "main": "Work",
  "accounts": [
    { "id": "side", "name": "Side project", "extra": 1 },
    { "id": "router", "name": "Router", "api": { "provider": "openrouter", "url": "", "region": "", "models": { "opus": "made-up/big", "sonnet": "made-up/medium", "haiku": "made-up/small" }, "budget": 25 }, "spent": { "month": "{{month}}", "dollars": 1.5 } }
  ],
  "emails": { "side": "dev@example.com", "gone": "nobody@example.com" },
  "colors": { "side": "teal" },
  "extra": true
}
`,
  // the added account's folder, as Claude Code keeps it: kept as it is
  'accounts/side/.claude.json': '{ "oauthAccount": { "emailAddress": "dev@example.com" }, "mcpServers": {}, "ownThing": true }\n',
  // Claude Code writes it: the server must leave it alone
  'accounts/side/.credentials.json': '{ "made": "up credentials, written by Claude Code" }\n',
  // usage counted for another agent, one hour of it too old to keep
  'agent-usage.json': `{"version":1,"buckets":[{"hour":"{{hourAgo 2d}}","provider":"codex","model":"made-up-model","project":"app","turns":3,"tokens":1200},{"hour":"{{hourAgo 100d}}","provider":"codex","model":"made-up-model","project":"app","turns":9}]}
`,
  // the saved agents
  'agents.json': `{
  "agents": [
    { "id": "writer", "name": "Writer", "role": "Docs", "prompt": "Write the guide.", "model": "", "effort": "low", "skills": ["proofread"], "extra": 1 },
    { "id": "developer", "name": "Pico", "role": "Developer", "prompt": "Build it.", "model": "", "effort": "", "skills": [] }
  ],
  "extra": true
}
`,
  // the key for Apple notifications, broken on purpose: nothing is sent
  'apns.json': `{ "keyId": "MADEUP0000", "teamId": "MADEUP0000", "topic": "com.example.made-up", "key": "made up: no key, so nothing goes to Apple" }
`,
  // a file a thread names: kept
  'attachments/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.txt': 'kept for the thread\n',
  // a file no thread names: swept
  'attachments/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb.txt': 'named by no thread\n',
  // the browser profile of a session that exists: kept
  'browsers/11111111-1111-4111-8111-111111111111/Preferences': 'made up profile\n',
  // the sites of the shared browser
  'browsers/_shared/open-space-sites.json': '["example.com","example.org"]\n',
  // the browser profile of no session: swept
  'browsers/stray-session/Preferences': 'made up profile\n',
  // a picture of computer use from an earlier run: removed at start
  'computer/pictures/last.png': 'made up picture\n',
  // the tags and titles of conversations
  'conversation-tags.json': `{
  "conversations": {
    "55555555-5555-4555-8555-555555555555": { "tags": ["billing", "old"], "title": "The export of last month", "extra": 1 }
  },
  "extra": true
}
`,
  // the crew
  'crew.json': `{
  "members": [
    { "name": "Sam", "self": true, "look": "kept as it is" },
    { "name": "Robin", "agent": { "role": "Reviewer", "prompt": "Read the diff.", "model": "", "effort": "", "skills": [] } }
  ],
  "extra": "dropped"
}
`,
  // the paired devices: in use, old, forgotten for too long, and one half written
  'devices.json': `{
  "devices": [
    { "id": "phone0000001", "name": "Sam's phone", "scope": "mobile", "via": "tailscale", "createdAt": "{{ago 12d}}", "lastSeenAt": "{{ago 1d}}", "lastAddress": "100.64.0.7", "tokenHash": "0000000000000000000000000000000000000000000000000000000000000001", "publicKey": "{{devicePublicKey}}",
      "push": { "endpoint": "https://fcm.googleapis.com/fcm/send/made-up-subscription", "p256dh": "{{pushPublicKey}}", "auth": "bWFkZS11cC1hdXRoLTE2Yg" },
      "apns": { "token": "000000000000000000000000000000000000000000000000000000000000000a", "sandbox": true },
      "extra": "kept" },
    { "id": "laptop000001", "name": "Old laptop", "scope": "computer", "createdAt": "{{ago 25d}}", "lastSeenAt": "{{ago 20d}}", "lastAddress": "100.64.0.8", "tokenHash": "0000000000000000000000000000000000000000000000000000000000000002", "publicKey": "{{devicePublicKey}}" },
    { "id": "idle00000001", "name": "Forgotten tablet", "scope": "mobile", "createdAt": "{{ago 90d}}", "lastSeenAt": "{{ago 45d}}", "lastAddress": "100.64.0.9", "tokenHash": "0000000000000000000000000000000000000000000000000000000000000003", "publicKey": "{{devicePublicKey}}" },
    { "id": "broken", "name": "Half written" }
  ],
  "extra": true
}
`,
  // the thread of a session, with a line cut by a crash and the names of files to keep
  'logs/11111111-1111-4111-8111-111111111111.jsonl': `{"seq":1,"at":"{{ago 3h}}","ev":{"k":"start","text":"Tidy the invoice page"}}
{"seq":2,"at":"{{ago 3h}}","ev":{"k":"say","who":"chef","text":"Done, the totals line up. See aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.txt and {{office}}/uploads/0123456789abcdef/notes.txt"}}
a line cut by a crash {"seq":3,
{"seq":3,"at":"{{ago 3h}}","ev":{"k":"end","ok":true,"text":"Done, the totals line up.","ms":1200}}
`,
  // a second thread
  'logs/22222222-2222-4222-8222-222222222222.jsonl': '{"seq":1,"at":"{{ago 1d}}","ev":{"k":"start","text":"Read the guide"}}\n',
  // a thread switched off long ago: swept
  'logs/off/44444444-4444-4444-8444-444444444444.jsonl': '{"seq":1,"at":"{{ago 40d}}","ev":{"k":"start","text":"A thread switched off long ago"}}\n',
  // a thread switched off lately: kept
  'logs/off/55555555-5555-4555-8555-555555555555.jsonl': '{"seq":1,"at":"{{ago 2d}}","ev":{"k":"start","text":"A thread switched off lately"}}\n',
  // the linked computers: a whole one, one without its cookie, one outside the tailnet
  'machines.json': `{
  "machines": [
    { "id": "box00001", "name": "Build box", "address": "https://made-up-box.invalid.ts.net", "cookie": "cookie000001.made-up-cookie-made-up-cookie-made-up-00000", "key": "{{machinePrivateKey}}", "extra": 1 },
    { "id": "box00002", "name": "Old box", "address": "https://made-up-old-box.invalid.ts.net" },
    { "id": "box00003", "name": "Elsewhere", "address": "https://example.com" }
  ],
  "extra": true
}
`,
  // the key of the MCP server for outside clients
  'mcp-key': 'made-up-external-mcp-key-made-up-external-0\n',
  // the folder the chat bots work in: left alone
  'messenger-agent/placeholder': 'made up\n',
  // the chat bots: linked, waiting for its code, and one without its token
  'messengers.json': `[
  { "id": "bot00001", "kind": "telegram", "name": "Phone bot", "token": "made-up-bot-token-1", "chatId": 4242, "username": "made_up_bot", "linkCode": null, "allSessions": true, "model": "", "conversation": "66666666-6666-4666-8666-666666666666", "keyRequests": [7], "lastAsked": "{{ago 1d}}", "extra": "kept" },
  { "id": "bot00002", "kind": "telegram", "name": "Unlinked bot", "token": "made-up-bot-token-2", "chatId": null, "username": null, "linkCode": "old-code", "allSessions": false, "model": "claude-haiku-5-5", "conversation": null },
  { "id": "nope", "name": "No token" }
]
`,
  // the page bundle served to phones: left alone
  'mobile-updates/readme.txt': 'made up bundle\n',
  // the variables of the mods, also of one in the Trash and one gone
  'mods-env.json': `{
  "notes": { "NOTES_KEY": "made-up-notes-key" },
  "oldmod": { "OLD_KEY": "made-up-old-key" },
  "spare": { "SPARE_KEY": "made-up-spare-key" },
  "vanished": { "LOST_KEY": "made-up-lost-key" }
}
`,
  // the version of each mod already seen
  'mods-seen.json': '{"notes":1,"spare":1}\n',
  // the mods put in the Trash
  'mods-trashed.json': '{"oldmod":{"name":"Old mod","path":"{{home}}/Trash/oldmod"}}\n',
  // the guide the server writes for the mods folder
  'mods/CLAUDE.md': 'The guide of the mods folder, written by Snowkite at each start when it has one.\n',
  // a mod's own store
  'mods/notes/.store/list.json': '{"items":["milk","stamps"]}\n',
  // a mod's own data
  'mods/notes/data/count.json': '{"count":2}\n',
  // the page of a mod
  'mods/notes/index.html': '<!doctype html><title>Notes</title><p>Made up.\n',
  // a mod that asks for a variable, with a field of the future
  'mods/notes/mod.json': `{ "name": "Notes", "description": "A list of things", "icon": "puzzle", "width": 380, "height": 320, "extra": "kept", "env": [{ "name": "NOTES_KEY", "label": "The key" }] }
`,
  // the page of a second mod
  'mods/spare/index.html': '<!doctype html><title>Spare</title><p>Made up.\n',
  // the second mod, the one a test removes
  'mods/spare/mod.json': '{ "name": "Spare", "description": "", "icon": "puzzle", "width": 380, "height": 320 }\n',
  // the key of web push, made at each run
  'push-vapid.json': '"{{vapid}}"\n',
  // the pairing secret
  'secret': 'made-up-pairing-secret-made-up-pairing-00000\n',
  // the sessions, one per state, one with fields of older versions, and one that cannot be read
  'sessions.json': `{
  "version": 1,
  "sessions": [
    {
      "id": "11111111-1111-4111-8111-111111111111", "cwd": "{{work}}", "state": "wait", "name": "Alpha",
      "title": "Tidy the invoice page", "model": "claude-haiku-5-5", "activeModel": "claude-haiku-5-5", "effort": "low",
      "permissionMode": "plan", "tags": ["billing"], "conversationId": "11111111-1111-4111-8111-111111111111",
      "stateSince": "{{ago 2h}}", "createdAt": "{{ago 3d}}", "turns": 3, "resumable": true, "seenSeq": 2,
      "command": "", "lastMessage": "Tidy the invoice page", "lastWords": "Done, the totals line up.",
      "result": { "text": "The totals line up.", "turn": 3 },
      "pending": [{ "id": "p1", "text": "Choose the colour of the button", "since": "{{ago 1h}}" }],
      "context": { "used": 1200, "max": 200000 },
      "cache": { "requests": [{ "at": "{{ago 2h}}", "model": "claude-haiku-5-5", "read": 900, "write": 200, "uncached": 100, "output": 50 }], "totals": { "requests": 1, "read": 900, "write": 200, "uncached": 100, "output": 50, "rebuilds": 0, "rebuildUsd": 0 } },
      "aFieldOfTheFuture": "dropped at the next save"
    },
    {
      "id": "22222222-2222-4222-8222-222222222222", "cwd": "{{work}}", "state": "work", "name": "Beta", "tag": "legacy",
      "stateSince": "{{ago 1d}}", "createdAt": "{{ago 4d}}", "turns": 1, "resumable": true,
      "restricted": true, "lastSeq": 2
    },
    {
      "id": "33333333-3333-4333-8333-333333333333", "cwd": "{{work}}", "state": "closed", "name": "Gamma",
      "permissionMode": "auto", "account": "side", "stateSince": "{{ago 5h}}", "createdAt": "{{ago 5d}}", "turns": 2, "resumable": true,
      "team": { "runId": "run00001", "teamId": "team0001", "name": "Build", "member": "m1" },
      "trigger": { "id": "trig0001", "name": "Morning check" }
    },
    { "id": "not an id", "cwd": "{{work}}", "state": "wait", "name": "Nobody" }
  ],
  "commands": [{ "name": "compact", "description": "Summarize the conversation" }],
  "quota": null,
  "quotas": {},
  "limitQuestions": [{ "id": "limit001", "account": "side", "direction": "away", "resetsAt": "{{in 30d}}", "sessions": ["33333333-3333-4333-8333-333333333333"] }]
}
`,
  // the settings, with a setting of the future
  'settings.json': `{
  "onboarded": true,
  "onboarding": 2,
  "notifications": false,
  "language": "en",
  "autoTag": false,
  "absenceRecap": false,
  "roots": ["{{roots}}"],
  "defaultFolder": "{{work}}",
  "threadFont": "mono",
  "model": "claude-haiku-5-5",
  "agentNote": "Keep answers short.",
  "savedTags": [{ "name": "billing", "hint": "invoices and payments" }],
  "favoriteNotes": ["Ideas.md"],
  "maxLive": 7,
  "customName": "Stand-in",
  "customCommand": "node {{project}}/server/fixtures/fake-acp-agent.mjs",
  "customWorker": false,
  "customModel": "",
  "aSettingOfTheFuture": { "kept": false }
}
`,
  // an unreadable settings file an earlier start set aside: left there
  'settings.json.corrupt-1700000000000': `{ "onboarded": true, "roots": [`,
  // a sound of the user
  'sounds/error.wav': 'made up sound\n',
  // the pipelines and their runs, one going and one ended
  'teams.json': `{
  "teams": [
    { "id": "team0001", "name": "Build", "note": "Build then review", "cwd": "{{work}}", "permissionMode": "auto", "createdAt": "{{ago 15d}}", "lead": { "name": "Lee", "prompt": "Lead.", "model": "", "effort": "" },
      "members": [{ "id": "m1", "name": "Dee", "job": "Developer", "command": "", "prompt": "Build.", "model": "", "effort": "", "after": [] }, { "id": "m2", "name": "Kit", "job": "Reviewer", "command": "", "prompt": "Review.", "model": "", "effort": "", "after": ["m1"] }], "extra": 1 }
  ],
  "runs": [
    { "id": "run00001", "teamId": "team0001", "teamName": "Build", "leadName": "Lee", "leadSessionId": "33333333-3333-4333-8333-333333333333", "at": "{{ago 1d}}", "task": "Add the export button",
      "members": [{ "memberId": "m1", "step": "started", "sessionId": "33333333-3333-4333-8333-333333333333", "startedAt": "{{ago 1d}}", "name": "Dee" }, { "memberId": "m2", "step": "waiting" }],
      "feed": [{ "id": 1, "at": "{{ago 1d}}", "kind": "message", "from": "m1", "text": "Starting." }], "tags": ["billing"], "extra": 1 },
    { "id": "run00000", "teamId": "team0001", "teamName": "Build", "at": "{{ago 6d}}", "task": "Fix the footer", "members": [{ "memberId": "m1", "step": "done", "verdict": "ok" }], "ended": true }
  ],
  "extra": true
}
`,
  // the keys of the triggers, also of one gone
  'trigger-keys.json': `{
  "trig0002": { "DEPLOY_TOKEN": "made-up-deploy-token" },
  "gone0001": { "OLD_TOKEN": "made-up-old-token" }
}
`,
  // the triggers: off, on, one that cannot be read, their runs, history and deleted ones
  'triggers.json': `{
  "triggers": [
    { "id": "trig0001", "name": "Morning check", "cwd": "{{work}}", "prompt": "Check the build.", "kind": "cron", "cron": "0 8 * * 1-5", "enabled": false, "token": "made-up-token-of-the-morning-check-0001", "createdAt": "{{ago 20d}}", "extra": 1 },
    { "id": "trig0002", "name": "On a push", "cwd": "{{work}}", "prompt": "Read what was pushed.", "kind": "webhook", "enabled": true, "token": "made-up-token-of-the-push-webhook-00002", "createdAt": "{{ago 10d}}", "model": "claude-haiku-5-5", "effort": "low", "permissionMode": "plan", "allowedTools": ["Bash(git log:*)"], "maxCost": 1.5, "maxMinutes": 20 },
    { "id": "not valid!", "name": "Broken", "cwd": "{{work}}", "prompt": "Never loaded." }
  ],
  "runs": [
    { "id": "frun0001", "triggerId": "trig0002", "at": "{{ago 1d}}", "source": "webhook", "outcome": "started", "sessionId": "33333333-3333-4333-8333-333333333333", "end": "succeeded", "told": true },
    { "id": "frun0002", "triggerId": "trig0002", "at": "{{ago 2d}}", "source": "webhook", "outcome": "queued" }
  ],
  "checkedAt": "{{ago 1d}}",
  "history": { "trig0002": [{ "at": "{{ago 3d}}", "by": { "kind": "page" }, "input": { "name": "On every push", "cwd": "{{work}}", "prompt": "Read it.", "kind": "webhook" } }] },
  "deleted": [{ "at": "{{ago 4d}}", "by": { "kind": "page" }, "trigger": { "id": "trig0003", "name": "Old sweep", "cwd": "{{work}}", "prompt": "Sweep.", "kind": "cron", "cron": "0 9 * * *", "token": "made-up-token-of-the-deleted-sweep-0003", "createdAt": "{{ago 30d}}" } }],
  "extra": true
}
`,
  // the folders the user trusts
  'trusted-folders.json': '{ "folders": ["{{realRoots}}/trusted"], "extra": true }\n',
  // an upload a thread names: kept
  'uploads/0123456789abcdef/notes.txt': 'made up notes\n',
  // an upload nothing names: swept
  'uploads/fedcba9876543210/leftover.txt': 'made up leftover\n',
  // what was counted in the conversations of Claude Code
  'usage-cache.json': `{"version":2,"files":{"{{home}}/.claude/projects/made-up/77777777-7777-4777-8777-777777777777.jsonl":{"size":10,"mtimeMs":1,"ino":1,"offset":10,"sessionId":"77777777-7777-4777-8777-777777777777","project":"cached-project","recent":[],"minutes":["{{minuteAgo 2d}}"],"buckets":[["{{hourAgo 2d}}","claude-haiku-5-5",0,100,200,0,0,0,4]],"rebuilds":[]}}}
`,
  // the names of the keys the app holds sealed
  'vault-keys.json': '{"triggers":{"trig0001":["VAULTED_TOKEN"]},"mods":{"notes":["VAULTED_KEY"]}}\n',
  // the models offered to the workers
  'worker-models.json': `{ "custom": [{ "id": "made-up-small", "name": "Small" }, { "id": "made-up-big" }], "codex": [{ "id": "made-up-codex" }] }
`,
  // the options of the workers
  'worker-options.json': '{ "custom": [] }\n',
};

export const UNIT = { d: 86_400_000, h: 3_600_000, m: 60_000 };

/** A file of FILES with its blanks filled: the folders of this run, dates near now, keys made for the run. */
export function filled(text: string, folders: Record<string, string>) {
  const now = Date.now();
  const pair = () => generateKeyPairSync('ec', { namedCurve: 'P-256' });
  const point = createECDH('prime256v1');
  point.generateKeys();
  const { x, y } = pair().publicKey.export({ format: 'jwk' });
  const privateKey = () => JSON.stringify(pair().privateKey.export({ format: 'jwk' }));
  return text
    .replace(/"\{\{(ago|in|hourAgo|minuteAgo) (\d+)([dhm])\}\}"/g, (_, kind: string, count: string, unit: 'd' | 'h' | 'm') => {
      const at = now + (kind === 'in' ? 1 : -1) * Number(count) * UNIT[unit];
      if (kind === 'hourAgo') return String(Math.floor(at / UNIT.h) * UNIT.h);
      return String(kind === 'minuteAgo' ? Math.floor(at / UNIT.m) : at);
    })
    .replaceAll('"{{devicePublicKey}}"', JSON.stringify({ kty: 'EC', crv: 'P-256', x, y }))
    .replaceAll('"{{machinePrivateKey}}"', privateKey)
    .replaceAll('"{{vapid}}"', privateKey)
    .replaceAll('{{pushPublicKey}}', point.getPublicKey('base64url'))
    .replaceAll('{{month}}', new Date(now).toISOString().slice(0, 7))
    // a blank and what follows it make a path of the system; all are inside a JSON string, where Windows' \ is escaped
    .replace(/\{\{(\w+)\}\}((?:\/[\w-]+)*)/g, (blank, name: string, under: string) => {
      if (!(name in folders)) return blank;
      return JSON.stringify(under ? path.join(folders[name], under) : folders[name]).slice(1, -1);
    });
}

/** Every file under `folder`, by its path from there, with `/` between names. */
export function filesUnder(folder: string, from = ''): string[] {
  return readdirSync(path.join(folder, from), { withFileTypes: true })
    .flatMap((entry) => (entry.isDirectory() ? filesUnder(folder, `${from}${entry.name}/`) : [`${from}${entry.name}`]))
    .sort();
}

// The bots of the folder make the server call Telegram: every call that leaves goes to this proxy instead, which refuses
// it. Node honours these variables from 22.21 and 24: an older one would reach the network, so these tests are left out.
const [major, minor] = process.versions.node.split('.').map(Number);
export const NO_PROXY_SUPPORT = !(major >= 24 || (major === 22 && minor >= 21));

export async function deadProxy(t: TestContext) {
  const asked = new Set<string>();
  const proxy = net.createServer((socket) => {
    socket.on('error', () => {});
    socket.once('data', (data) => {
      asked.add(String(data).split(' ')[1]);
      socket.end('HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n');
    });
  });
  await new Promise<void>((resolve) => proxy.listen(0, '127.0.0.1', resolve));
  t.after(() => void proxy.close());
  const url = `http://127.0.0.1:${(proxy.address() as net.AddressInfo).port}`;
  return { asked, env: { NODE_USE_ENV_PROXY: '1', HTTP_PROXY: url, HTTPS_PROXY: url, NO_PROXY: '127.0.0.1,localhost' } };
}
