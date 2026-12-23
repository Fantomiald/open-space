import assert from 'node:assert/strict';
import { mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import type { PullRequestLink, ResultInfo, SessionInfo } from '../shared/protocol.ts';
import type { LibraryAgent } from '../shared/agents.ts';
import { DEFAULT_TEAM, heldByKo, KEPT_ENDED_POSTS, KEPT_TEAM_RUNS, MAX_CHATTER, MAX_POST, nextSteps, parseTeamInput, taggedNames, unknownTags, type TeamInput, type TeamMember } from '../shared/teams.ts';
import { parseClientMessage } from './messages.ts';
import { defused, Teams, unsigned, type StartAsked, type TeamsOptions } from './teams.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'teams-'));
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));

const member = (id: string, name: string, fields: Partial<TeamMember> = {}): TeamMember => ({ id, name, job: '', command: '', prompt: '', model: '', effort: '', after: [], ...fields });
const input = (fields: Partial<TeamInput> = {}): TeamInput => ({
  ...DEFAULT_TEAM, name: 'Mobile app', cwd: '/work/app', lead: { name: 'Nora', prompt: 'Split the work.', model: '', effort: '' },
  members: [
    member('m1', 'Zoé', { command: 'kit:design' }),
    member('m2', 'Malo'),
    member('m3', 'Léo', { after: ['m2'] }),
    member('m4', 'Lina', { after: ['m1'], wait: { kind: 'you' } }),
  ],
  ...fields,
});

type Ways = Pick<LibraryAgent, 'role' | 'prompt' | 'model' | 'effort' | 'skills'>;

function setup(agents: Record<string, Ways> = {}, more: Partial<TeamsOptions> = {}, file = path.join(mkdtempSync(path.join(base, 'office-')), 'teams.json')) {
  const started: StartAsked[] = [];
  const released: string[] = [];
  const paused = new Set<string>();
  const sent: { sessionId: string; text: string }[] = [];
  const states = new Map<string, SessionInfo['state']>();
  const said = new Map<string, string>();
  let count = 0;
  const teams = new Teams({
    file,
    start: async (asked) => {
      started.push(asked);
      const id = `s${++count}`;
      states.set(id, 'work');
      return { id } as SessionInfo;
    },
    send: (sessionId, text) => sent.push({ sessionId, text }),
    sessionState: (id) => states.get(id) ?? null,
    lastWords: (id) => said.get(id) ?? '',
    allowedFolder: (cwd) => (cwd.startsWith('/work') ? cwd : null),
    user: () => 'Julien',
    onChange: () => {},
    log: () => {},
    agent: (id) => agents[id],
    release: (id) => released.push(id),
    paused: (id) => paused.has(id),
    ...more,
  });
  return { teams, started, sent, states, said, released, paused, file };
}

async function launched(fields: Partial<TeamInput> = {}, agents: Record<string, Ways> = {}, more: Partial<TeamsOptions> = {}) {
  const made = setup(agents, more);
  const saved = await made.teams.save(undefined, input(fields));
  assert.ok('team' in saved);
  const run = await made.teams.launch(saved.team.id, 'Ship it');
  assert.ok('teamId' in run);
  return { ...made, team: saved.team, run };
}

describe('teams', () => {
  it('keeps two runs of the same pipeline apart: a tag reaches the agent of its own run', async () => {
    const { teams, sent, started, team } = await launched();
    const second = await teams.launch(team.id, 'Another ticket');
    assert.ok('teamId' in second);
    const malo = second.members.find((each) => each.memberId === 'm2')!.sessionId!;
    sent.length = 0;
    await teams.say(second.leadSessionId!, '@Malo which server?');
    assert.deepEqual(sent.map((each) => each.sessionId), [malo]);
    assert.ok(started[0].prompt.includes('@Zoé, @Malo, @Léo, @Lina'), 'the lead is told the exact names');
    assert.ok(!/@(Développeur|Developer|Relecteur|Reviewer|Testeur)/.test(started.map((each) => each.prompt).join()));
    assert.deepEqual(teams.lostTags(second.id, '@Développeur @Malo @Julien look'), ['@Développeur']);
  });

  it('finds the tags that name nobody, not a path, a package nor an email', () => {
    assert.deepEqual(unknownTags('@Développeur and @Dev, see @src/app.ts, @types/node, a@b.fr, @README.md', ['Dev']), ['@Développeur']);
  });

  it('refuses loops, unknown waits and repeated names', () => {
    assert.deepEqual(parseTeamInput(input({ members: [member('m1', 'A', { after: ['m2'] }), member('m2', 'B', { after: ['m1'] })] })), { error: 'cycle' });
    assert.deepEqual(parseTeamInput(input({ members: [member('m1', 'A', { after: ['m9'] })] })), { error: 'after' });
    assert.deepEqual(parseTeamInput(input({ members: [member('m1', 'Nora')] })), { error: 'member' });
    assert.deepEqual(parseTeamInput(input({ members: [member('m1', 'A', { command: 'rm -rf' })] })), { error: 'command' });
    assert.ok('input' in parseTeamInput(input()));
  });

  it('takes an agent\'s own model id such as provider/model, but only for a member on that agent', () => {
    const own = parseTeamInput(input({ members: [member('m1', 'Codie', { provider: 'opencode', model: 'acme/model-1:fast' })] }));
    assert.ok('input' in own);
    assert.equal(own.input.members[0].model, 'acme/model-1:fast');
    assert.deepEqual(parseTeamInput(input({ members: [member('m1', 'Clo', { model: 'acme/model-1' })] })), { error: 'model' });
  });

  it('runs an agent on another provider when it names one, Claude otherwise, and refuses one that is not an agent', async () => {
    const parsed = parseTeamInput(input({ members: [member('m1', 'Codie', { provider: 'codex' }), member('m2', 'Clo', { provider: 'claude' } as unknown as Partial<TeamMember>)] }));
    assert.ok('input' in parsed);
    assert.deepEqual(parsed.input.members.map((each) => each.provider), ['codex', undefined]);
    const roled = parseTeamInput(input({ members: [member('m1', 'Codie', { provider: 'codex', role: 'reviewer' })] }));
    assert.ok('input' in roled && roled.input.members[0].role === 'reviewer', 'the role stays on an agent');
    assert.deepEqual(parseTeamInput(input({ members: [member('m1', 'Codie', { provider: 'nope' } as unknown as Partial<TeamMember>)] })), { error: 'invalid' });
    const { teams, started } = setup();
    const saved = await teams.save(undefined, input({ members: [member('m1', 'Codie', { provider: 'codex' })] }));
    assert.ok('team' in saved);
    await teams.launch(saved.team.id, 'Ship it');
    assert.equal(started.find((each) => each.name === 'Codie')?.provider, 'codex');
  });

  it('starts the lead and the launch agents, marks the one waiting for the user ready later', async () => {
    const { teams, started } = setup();
    const saved = await teams.save(undefined, input());
    assert.ok('team' in saved);
    const run = await teams.launch(saved.team.id, 'Ship Gratitude');
    assert.ok('teamId' in run);
    assert.deepEqual(started.map((each) => each.name), ['Nora', 'Zoé', 'Malo']);
    assert.match(started[1].prompt, /^\/kit:design /);
    assert.match(started[0].prompt, /Ship Gratitude/);
    assert.deepEqual(run.members.map((each) => each.step), ['started', 'started', 'waiting', 'waiting']);
  });

  it('wakes the agents waiting for one that finished, tells the lead, and waits for the user\'s go', async () => {
    const { teams, started, sent, said } = setup();
    const saved = await teams.save(undefined, input());
    assert.ok('team' in saved);
    const run = await teams.launch(saved.team.id, 'Ship it');
    assert.ok('teamId' in run);
    const [lead, zoe, malo] = ['s1', 's2', 's3'];
    said.set(malo, 'Deployed api.app');
    await teams.turnEnded(malo, 'done');
    assert.equal(started.at(-1)?.name, 'Léo');
    assert.match(started.at(-1)!.prompt, /Deployed api\.app/);
    assert.ok(sent.some((each) => each.sessionId === lead && each.text.includes('Malo')));
    await teams.turnEnded(zoe, 'done');
    assert.equal(teams.run(run.id)!.members[3].step, 'ready');
    assert.ok(!started.some((each) => each.name === 'Lina'));
    assert.equal(await teams.approve(run.id, 'm4'), true);
    assert.equal(started.at(-1)?.name, 'Lina');
    await teams.turnEnded(zoe, 'done');
    assert.equal(started.filter((each) => each.name === 'Lina').length, 1);
  });

  it('keeps the tags of a run, tidied', async () => {
    const { teams } = setup();
    const saved = await teams.save(undefined, input());
    assert.ok('team' in saved);
    const run = await teams.launch(saved.team.id, 'Ship it');
    assert.ok('teamId' in run);
    await teams.setTags(run.id, [' PROJ-1371 ', 'proj-1371', 'Acme']);
    assert.deepEqual(teams.run(run.id)!.tags, ['PROJ-1371', 'Acme']);
    await teams.renameTag('acme', 'Globex');
    assert.deepEqual(teams.run(run.id)!.tags, ['PROJ-1371', 'Globex']);
    await teams.setTags(run.id, []);
    assert.equal(teams.run(run.id)!.tags, undefined);
  });

  it('shows a progress update in the room without waking anyone, and still delivers one that tags someone', async () => {
    const { teams, sent } = setup();
    const saved = await teams.save(undefined, input());
    assert.ok('team' in saved);
    const run = await teams.launch(saved.team.id, 'Ship it');
    assert.ok('teamId' in run);
    const before = sent.length;
    assert.deepEqual(await teams.say('s3', 'Diving into the API', true), { ok: true, to: [] });
    assert.equal(sent.length, before);
    assert.equal(teams.run(run.id)!.feed!.at(-1)?.text, 'Diving into the API');
    assert.equal(teams.run(run.id)!.chatter ?? 0, 0);
    assert.deepEqual(await teams.say('s3', '@Léo it is up', true), { ok: true, to: ['Léo'] });
  });

  it('keeps the team\'s feed: the task, what each says, unlocks, messages between them, the user\'s words', async () => {
    const { teams, sent, said } = setup();
    const saved = await teams.save(undefined, input());
    assert.ok('team' in saved);
    const run = await teams.launch(saved.team.id, 'Ship it');
    assert.ok('teamId' in run);
    said.set('s3', 'Server up');
    await teams.turnEnded('s3', 'done');
    assert.deepEqual(await teams.say('s3', '@Léo terms please, @Lina the API is up'), { ok: true, to: ['Léo', 'Lina'] });
    assert.deepEqual(await teams.say('s3', 'done here'), { ok: true, to: ['Nora'] });
    assert.equal(await teams.userSays(run.id, '@Malo faster'), true);
    const feed = teams.run(run.id)!.feed!;
    assert.deepEqual(feed.map((post) => post.kind), ['user', 'say', 'unlock', 'message', 'message', 'user']);
    assert.deepEqual(feed[2].members, ['m3']);
    assert.deepEqual(feed[3].members, ['m3', 'm4']);
    assert.ok(sent.some((each) => each.sessionId === 's4' && each.text.includes('terms please')));
    assert.ok(sent.some((each) => each.sessionId === 's1' && each.text.includes('done here')));
    assert.ok(sent.some((each) => each.sessionId === 's3' && each.text === '@Malo faster'));
    said.set('s3', 'on it');
    await teams.turnEnded('s3', 'done');
    assert.equal(teams.run(run.id)!.feed!.at(-1)?.text, 'on it');
    said.set('s3', 'quiet turn');
    await teams.turnEnded('s3', 'done');
    assert.equal(teams.run(run.id)!.feed!.at(-1)?.text, 'on it');
  });

  it('stops passing messages on after a long back-and-forth, until the user writes', async () => {
    const { teams, sent } = setup();
    const saved = await teams.save(undefined, input());
    assert.ok('team' in saved);
    const run = await teams.launch(saved.team.id, 'Ship it');
    assert.ok('teamId' in run);
    for (let count = 1; count < MAX_CHATTER; count++) await teams.say('s2', `@Malo round ${count}`);
    assert.deepEqual(await teams.say('s2', '@Malo last one'), { ok: true, to: ['Malo'] });
    assert.ok(sent.some((each) => each.sessionId === 's1' && each.text.includes(`${MAX_CHATTER}`)));
    const before = sent.length;
    assert.deepEqual(await teams.say('s2', '@Malo again'), { ok: true, to: [], paused: true });
    assert.equal(sent.length, before);
    assert.equal(teams.run(run.id)!.feed!.at(-1)?.text, '@Malo again');
    await teams.userSays(run.id, 'go on');
    assert.deepEqual(await teams.say('s2', '@Malo back'), { ok: true, to: ['Malo'] });
  });

  it('posts an agent\'s end-of-part report in the thread, after what it said on the way', async () => {
    const { teams, said } = setup();
    const saved = await teams.save(undefined, input());
    assert.ok('team' in saved);
    const run = await teams.launch(saved.team.id, '');
    assert.ok('teamId' in run);
    await teams.say('s3', '@Léo the server is up, can you check?');
    await teams.userSays(run.id, '@Malo nice');
    said.set('s3', 'Server written and deployed, Léo is checking it.');
    await teams.turnEnded('s3', 'done');
    const mine = teams.run(run.id)!.feed!.filter((post) => post.from === 'm2');
    assert.deepEqual(mine.map((post) => post.kind), ['message', 'say']);
    assert.equal(mine[1].text, 'Server written and deployed, Léo is checking it.');
  });

  it('posts no report right after what the agent just said in the room: it would say it twice', async () => {
    const { teams, said } = setup();
    const saved = await teams.save(undefined, input());
    assert.ok('team' in saved);
    const run = await teams.launch(saved.team.id, '');
    assert.ok('teamId' in run);
    await teams.say('s3', '@Léo it is done already, can you check?');
    said.set('s3', 'Done already, I told Léo.');
    await teams.turnEnded('s3', 'done');
    assert.deepEqual(teams.run(run.id)!.feed!.filter((post) => post.from === 'm2').map((post) => post.kind), ['message']);
  });

  it('posts no report from a reviewer whose work sent back is being reworked: its note said it', async () => {
    const { teams, said } = setup();
    const saved = await teams.save(undefined, input({ members: [member('m1', 'Dev'), member('m2', 'Rémi', { after: ['m1'] })] }));
    assert.ok('team' in saved);
    const run = await teams.launch(saved.team.id, '');
    assert.ok('teamId' in run);
    said.set('s2', 'Page done.');
    await teams.turnEnded('s2', 'done');
    assert.deepEqual(await teams.sendBack(run.id, 'm1', 'The button does nothing.', 'm2'), { ok: true });
    said.set('s3', 'Sent back to Dev.');
    await teams.turnEnded('s3', 'done');
    assert.ok(!teams.run(run.id)!.feed!.some((post) => post.text === 'Sent back to Dev.'));
  });

  it('says an agent finished when it ends its part without a word', async () => {
    const { teams, said } = setup();
    const saved = await teams.save(undefined, input());
    assert.ok('team' in saved);
    const run = await teams.launch(saved.team.id, '');
    assert.ok('teamId' in run);
    said.set('s3', '');
    await teams.turnEnded('s3', 'done');
    const feed = teams.run(run.id)!.feed!;
    assert.deepEqual(feed[0].members, ['m2']);
    assert.equal(feed[0].kind, 'done');
  });

  it('shows the files an agent sent the user in the thread, under its name', async () => {
    const { teams } = setup();
    const saved = await teams.save(undefined, input());
    assert.ok('team' in saved);
    const run = await teams.launch(saved.team.id, '');
    assert.ok('teamId' in run);
    await teams.filesSent('s3', 'The new banner', [{ title: 'banner.png', stored: `${'a'.repeat(64)}.png`, image: true, size: 1200 }]);
    const post = teams.run(run.id)!.feed!.at(-1)!;
    assert.equal(post.from, 'm2');
    assert.equal(post.text, 'The new banner');
    assert.equal(post.files?.[0]?.title, 'banner.png');
  });

  it('keeps a long report whole in the room, and says when one had to be cut', async () => {
    const { teams, said, run, sent, file } = await launched();
    const report = `## Report\n\n${'a line of the report\n'.repeat(500)}END`;
    assert.ok(report.length > 6000);
    said.set('s3', report);
    await teams.turnEnded('s3', 'done');
    const whole = teams.run(run.id)!.feed!.findLast((post) => post.kind === 'say')!;
    assert.equal(whole.text, report);
    assert.equal(whole.cut, undefined);
    assert.ok(sent.some((each) => each.sessionId === 's1' && each.text.includes('END')), 'the lead gets it whole too');
    await teams.say('s2', `\`\`\`\n${'const a = 1;\n'.repeat(3000)}\`\`\``, true);
    const long = teams.run(run.id)!.feed!.at(-1)!;
    assert.ok(long.text!.length <= MAX_POST);
    assert.match(long.text!, /const a = 1;\n```\n\n…$/);
    assert.equal(long.cut, true);
    const again = setup({}, {}, file).teams;
    await again.load();
    const feed = teams.run(run.id)!.feed!.map((post) => [post.text, post.cut]);
    assert.deepEqual(again.run(run.id)!.feed!.slice(0, feed.length).map((post) => [post.text, post.cut]), feed);
  });

  it('shows more than ten files an agent sent, and says when some are left out', async () => {
    const { teams, run } = await launched();
    const files = (count: number) => Array.from({ length: count }, (_, index) => ({ title: `${index}.png`, stored: `${'a'.repeat(64)}.png`, image: true, size: 1 }));
    await teams.filesSent('s3', '', files(25));
    assert.equal(teams.run(run.id)!.feed!.at(-1)!.files!.length, 25);
    await teams.filesSent('s3', '', files(200));
    const post = teams.run(run.id)!.feed!.at(-1)!;
    assert.ok(post.files!.length < 200);
    assert.equal(post.cut, true);
  });

  const image = { mediaType: 'image/png' as const, data: 'aGk=' };
  const picture = `${'c'.repeat(64)}.png`;
  const upload = { id: `${'d'.repeat(16)}/prices.csv`, name: 'prices.csv', size: 8 };
  const attachments: Partial<TeamsOptions> = {
    keepAttached: ({ images, files }) => ({ ...(images?.length ? { images: [picture] } : {}), ...(files?.length ? { uploads: [upload] } : {}) }),
    keptImage: (name) => (name === picture ? image : null),
  };

  it('shows what the user attached in their post, a message without words too, and keeps it after a restart', async () => {
    const handed: unknown[] = [];
    const { teams, run, file } = await launched({}, {}, { ...attachments, send: (sessionId, text, attached) => handed.push({ sessionId, text, attached }) });
    assert.equal(await teams.userSays(run.id, '', { images: [image], files: [upload.id] }), true);
    const post = teams.run(run.id)!.feed!.at(-1)!;
    assert.deepEqual([post.kind, post.images, post.uploads, post.text], ['user', [picture], [upload], undefined]);
    assert.deepEqual(handed.at(-1), { sessionId: 's1', text: '', attached: { images: [image], files: [upload.id] } });
    assert.equal(await teams.userSays(run.id, '  '), false, 'nothing at all is not a message');
    const again = setup({}, attachments, file).teams;
    await again.load();
    const kept = again.run(run.id)!.feed!.findLast((each) => each.kind === 'user')!;
    assert.deepEqual([kept.images, kept.uploads], [[picture], [upload]]);
  });

  it('gives an agent that starts later what the user attached for it', async () => {
    const { teams, run, started } = await launched({}, {}, attachments);
    await teams.userSays(run.id, '@Léo use these prices', { images: [image], files: [upload.id] });
    await teams.turnEnded('s3', 'done');
    const asked = started.at(-1)!;
    assert.equal(asked.name, 'Léo');
    assert.match(asked.prompt, /use these prices/);
    assert.deepEqual(asked.attached, { images: [image], files: [upload.id] });
    assert.equal(started[1].attached, undefined);
  });

  it('gives the lead what the user wrote while it waited for a place', async () => {
    const handed: unknown[] = [];
    let place = () => {};
    let count = 0;
    const { teams } = setup({}, {
      ...attachments, send: (sessionId, text, attached) => handed.push({ sessionId, text, attached }),
      start: async (asked, onWait) => {
        if (asked.member === 'lead') { onWait(1); await new Promise<void>((resolve) => { place = resolve; }); }
        return { id: `s${++count}` } as SessionInfo;
      },
    });
    const saved = await teams.save(undefined, input());
    assert.ok('team' in saved);
    const run = await teams.launch(saved.team.id, 'Ship it');
    assert.ok('teamId' in run);
    await teams.userSays(run.id, 'With this file', { files: [upload.id] });
    assert.deepEqual(handed, []);
    place();
    await new Promise((resolve) => { setTimeout(resolve, 20); });
    assert.deepEqual(handed, [{ sessionId: 's1', text: 'With this file', attached: { files: [upload.id] } }]);
  });

  it('shows a page an agent published, once however often it is published, and who drew a picture', async () => {
    const { teams, run, file } = await launched();
    const page = { title: 'Plan', url: 'https://claude.ai/artifact/abc', stored: `${'e'.repeat(64)}.html`, bundle: null };
    await teams.pagePublished('s3', { ...page, title: 'Draft' });
    await teams.filesSent('s2', 'By Codex', [{ title: 'p.png', stored: picture, image: true, size: 9 }], undefined, { by: 'codex', prompt: 'a lighthouse', width: 10, height: 20 });
    await teams.pagePublished('s3', page);
    const feed = teams.run(run.id)!.feed!;
    assert.deepEqual(feed.flatMap((post) => post.page ?? []), [page]);
    assert.equal(new Set(feed.map((post) => post.id)).size, feed.length);
    const again = setup({}, {}, file).teams;
    await again.load();
    const kept = again.run(run.id)!.feed!;
    assert.deepEqual(kept.findLast((post) => post.page)!.page, page);
    assert.deepEqual(kept.findLast((post) => post.generated)!.generated, { by: 'codex', prompt: 'a lighthouse', width: 10, height: 20 });
  });

  it('shows an agent\'s result card in the thread, one without a picture too, and keeps it after a restart', async () => {
    const file = path.join(mkdtempSync(path.join(base, 'office-')), 'teams.json');
    const { teams } = setup({}, {}, file);
    const saved = await teams.save(undefined, input());
    assert.ok('team' in saved);
    const run = await teams.launch(saved.team.id, '');
    assert.ok('teamId' in run);
    const lines = Array.from({ length: 60 }, (_, index) => `line ${index}`);
    const result: ResultInfo = { title: 'VAT', labels: [], checks: [{ command: 'npm test', label: 'Tests', status: 'passed', fixed: true, output: { lines, total: 90, end: ['# pass 48'], tests: { passed: 48, failed: 0 } } }] };
    await teams.filesSent('s3', 'VAT', [], result);
    const kept = { ...result, checks: [{ ...result.checks[0], output: { lines: lines.slice(0, 8), total: 90, end: ['# pass 48'], tests: { passed: 48, failed: 0 } } }] };
    const post = teams.run(run.id)!.feed!.at(-1)!;
    assert.equal(post.from, 'm2');
    assert.deepEqual(post.result, kept);
    const again = setup({}, {}, file).teams;
    await again.load();
    assert.deepEqual(again.run(run.id)!.feed!.findLast((each) => each.result)?.result, kept);
  });

  it('keeps the lead quiet unless it answers the user or sums up', async () => {
    const { teams, said } = setup();
    const saved = await teams.save(undefined, input());
    assert.ok('team' in saved);
    const run = await teams.launch(saved.team.id, '');
    assert.ok('teamId' in run);
    said.set('s1', 'Team launched, splitting the work.');
    await teams.turnEnded('s1', 'done');
    assert.equal(teams.run(run.id)!.feed, undefined);
    await teams.userSays(run.id, 'where are we?');
    said.set('s1', 'Zoé designs, Malo deploys.');
    await teams.turnEnded('s1', 'done');
    assert.equal(teams.run(run.id)!.feed!.at(-1)?.text, 'Zoé designs, Malo deploys.');
  });

  it('only counts an agent\'s turn, not the lead\'s', async () => {
    const { teams, started } = setup();
    const saved = await teams.save(undefined, input());
    assert.ok('team' in saved);
    await teams.launch(saved.team.id, '');
    await teams.turnEnded('s1', 'done');
    assert.equal(started.length, 3);
  });

  it('finds what to start from the steps alone', () => {
    const team = { ...input(), id: 'abcdefgh12', createdAt: 0 };
    assert.deepEqual(nextSteps(team, [
      { memberId: 'm1', step: 'done' }, { memberId: 'm2', step: 'started' }, { memberId: 'm3', step: 'waiting' }, { memberId: 'm4', step: 'waiting', approved: true },
    ]), { start: ['m4'], ready: [], unready: [] });
  });

  it('holds those after a reviewer while the work it sent back is being reworked', () => {
    const team = { ...input({ members: [member('m1', 'Dev'), member('m2', 'Rémi', { after: ['m1'] }), member('m3', 'Pia', { after: ['m2'] })] }), id: 'abcdefgh12', createdAt: 0 };
    assert.deepEqual(nextSteps(team, [{ memberId: 'm1', step: 'started', returnTo: 'm2' }, { memberId: 'm2', step: 'done' }, { memberId: 'm3', step: 'waiting' }]), { start: [], ready: [], unready: [] });
    assert.deepEqual(nextSteps(team, [{ memberId: 'm1', step: 'done' }, { memberId: 'm2', step: 'done' }, { memberId: 'm3', step: 'waiting' }]), { start: ['m3'], ready: [], unready: [] });
    assert.deepEqual(nextSteps(team, [{ memberId: 'm1', step: 'started', sentBack: 1 }, { memberId: 'm2', step: 'done' }, { memberId: 'm3', step: 'waiting' }]), { start: [], ready: [], unready: [] });
  });

  it('starts an agent waiting for any of several once the first is done', () => {
    const team = { ...input({ members: [member('m1', 'Zoé'), member('m2', 'Malo'), member('m3', 'Léo', { after: ['m1', 'm2'], afterAny: true })] }), id: 'abcdefgh12', createdAt: 0 };
    assert.deepEqual(nextSteps(team, [{ memberId: 'm1', step: 'started' }, { memberId: 'm2', step: 'started' }, { memberId: 'm3', step: 'waiting' }]), { start: [], ready: [], unready: [] });
    assert.deepEqual(nextSteps(team, [{ memberId: 'm1', step: 'started' }, { memberId: 'm2', step: 'done' }, { memberId: 'm3', step: 'waiting' }]), { start: ['m3'], ready: [], unready: [] });
  });

  it('keeps the names of a run even once the team changes', async () => {
    const { teams } = setup();
    const saved = await teams.save(undefined, input());
    assert.ok('team' in saved);
    const run = await teams.launch(saved.team.id, '');
    assert.ok('teamId' in run);
    assert.equal(run.leadName, 'Nora');
    assert.deepEqual(run.members.map((each) => each.name), ['Zoé', 'Malo', 'Léo', 'Lina']);
  });

  it('takes the team messages from the page', () => {
    assert.deepEqual(parseClientMessage({ t: 'approveTeamMember', runId: 'abcdef1234567890', memberId: 'm2' }), { t: 'approveTeamMember', runId: 'abcdef1234567890', memberId: 'm2' });
    assert.deepEqual(parseClientMessage({ t: 'approveTeamMember', runId: 'abcdef1234567890', memberId: 'm2', go: false, words: ' not yet ' }), { t: 'approveTeamMember', runId: 'abcdef1234567890', memberId: 'm2', go: false, words: 'not yet' });
    assert.deepEqual(parseClientMessage({ t: 'sendBackTeamMember', runId: 'abcdef1234567890', memberId: 'm2', note: 'fix the euros' }), { t: 'sendBackTeamMember', runId: 'abcdef1234567890', memberId: 'm2', note: 'fix the euros' });
    assert.equal(parseClientMessage({ t: 'sendBackTeamMember', runId: 'abcdef1234567890', memberId: '../' , note: '' }), null);
    assert.equal(parseClientMessage({ t: 'launchTeam', id: '../x', task: 'a' }), null);
  });
  it('gives a mission member its agent of the library: role, way of working, model, skills', async () => {
    const { teams, started } = setup({ designer: { role: 'Designer', prompt: 'Start from real apps.', model: 'haiku', effort: '', skills: ['kit:design'] } });
    const saved = await teams.save(undefined, input({ members: [member('m1', 'Lulu', { agent: 'designer' }), member('m2', 'Eva', { agent: 'designer', model: 'sonnet' }), member('m3', 'Tom', { agent: 'gone' })] }));
    assert.ok('team' in saved);
    await teams.launch(saved.team.id, 'Paywall');
    const [lulu, eva, tom] = started.filter((each) => each.member !== 'lead');
    assert.equal(lulu.model, 'haiku');
    assert.equal(eva.model, 'sonnet');
    assert.equal(lulu.agent, 'designer', 'the session is tagged with its agent, for its look');
    assert.equal(tom.agent, undefined, 'an agent removed since: a plain session');
    for (const each of ['Designer', 'Start from real apps.', '/kit:design']) assert.ok(lulu.prompt.includes(each), each);
    assert.ok(started.find((each) => each.member === 'lead')!.prompt.includes('Eva (Designer)'));
  });

  it('tells which agent a session is, and follows the crew agents moved to the library', async () => {
    const { teams } = setup({ designer: { role: 'Designer', prompt: '', model: '', effort: '', skills: [] } });
    const saved = await teams.save(undefined, input({ members: [member('m1', 'Ana', { agent: 'Ana' }), member('m2', 'Lulu', { agent: 'designer' })] }));
    assert.ok('team' in saved);
    await teams.relinkAgents(new Map([['Ana', 'a1b2c3d4e5f6']]));
    assert.deepEqual(teams.get(saved.team.id)!.members.map((each) => [each.name, each.agent]), [['Ana', 'a1b2c3d4e5f6'], ['Lulu', 'designer']]);
    await teams.launch(saved.team.id, '');
  });

  it('names the members of an agent after its role once first names are gone', async () => {
    const { teams } = setup({ developer: { role: 'Développeur', prompt: '', model: '', effort: '', skills: [] } });
    const saved = await teams.save(undefined, input({ members: [member('m1', 'Pico', { agent: 'developer' }), member('m2', 'Pico 2', { agent: 'developer' }), member('m3', 'Eva')] }));
    assert.ok('team' in saved);
    await teams.renameAgents(new Map([['developer', { from: 'Pico', to: 'Développeur' }]]));
    assert.deepEqual(teams.get(saved.team.id)!.members.map((each) => each.name), ['Développeur', 'Développeur 2', 'Eva']);
  });

  it('finds mentions by the longest name, spaces and brackets included', () => {
    assert.deepEqual(taggedNames('@Pico 2 can you check, @pico?', ['Pico', 'Pico 2']), ['Pico 2', 'Pico']);
    assert.deepEqual(taggedNames('ping @Zoé (design) now', ['Zoé (design)', 'Zoé']), ['Zoé (design)']);
    assert.deepEqual(taggedNames('@a[b* hi', ['a[b*']), ['a[b*']);
    assert.deepEqual(taggedNames('mail me at x@Pico.fr', ['Pico']), []);
  });

  it('delivers to the agent whose name has a space, not the one it starts like', async () => {
    const { teams, sent } = await launched({ members: [member('m1', 'Pico'), member('m2', 'Pico 2')] });
    assert.deepEqual(await teams.say('s1', '@Pico 2 your turn'), { ok: true, to: ['Pico 2'] });
    assert.ok(sent.some((each) => each.sessionId === 's3' && each.text.includes('your turn')));
    assert.ok(!sent.some((each) => each.sessionId === 's2' && each.text.includes('your turn')));
  });

  it('gives the second copy of a library agent another look', async () => {
    const { started } = await launched({ members: [member('m1', 'Lulu', { agent: 'designer' }), member('m2', 'Lulu 2', { agent: 'designer' })] }, { designer: { role: 'Designer', prompt: '', model: '', effort: '', skills: [] } });
    assert.deepEqual(started.filter((each) => each.member !== 'lead').map((each) => each.copy), [undefined, 1]);
  });

  it('marks an agent whose session died interrupted, tells the lead, and relaunches it in the same session', async () => {
    const { teams, run, sent } = await launched();
    await teams.turnEnded('s3', 'exited');
    const now = teams.run(run.id)!;
    assert.equal(now.members[1].step, 'interrupted');
    assert.equal(now.feed!.at(-1)?.kind, 'interrupted');
    assert.ok(sent.some((each) => each.sessionId === 's1' && each.text.includes('Malo')));
    assert.equal(await teams.relaunch(run.id, 'm2'), true);
    assert.equal(teams.run(run.id)!.members[1].step, 'started');
    assert.equal(sent.at(-1)?.sessionId, 's3');
    assert.equal(await teams.relaunch(run.id, 'm2'), false, 'only once stopped');
  });

  it('starts an agent again in a new session when its own is gone', async () => {
    const { teams, run, states, started } = await launched();
    await teams.turnEnded('s3', 'exited');
    states.delete('s3');
    assert.equal(await teams.relaunch(run.id, 'm2'), true);
    const member = teams.run(run.id)!.members[1];
    assert.deepEqual([member.step, member.sessionId, started.at(-1)?.member], ['started', 's4', 'm2']);
  });

  for (const how of ['forget', 'end'] as const) {
    it(`lets no session of a group ${how === 'forget' ? 'switched off' : 'put to rest'} while it was starting live on`, async () => {
      const dropped: [string, boolean][] = [];
      let open = () => {};
      const gate = new Promise<void>((resolve) => { open = resolve; });
      let count = 0;
      const made = setup({}, {
        start: async (asked) => { if (asked.member !== 'lead') await gate; return { id: `s${++count}` } as SessionInfo; },
        dropped: (id, forgotten) => dropped.push([id, forgotten]),
      });
      const saved = await made.teams.save(undefined, input());
      assert.ok('team' in saved);
      const launching = made.teams.launch(saved.team.id, 'Ship it');
      await new Promise((resolve) => setImmediate(resolve));
      const run = made.teams.state().runs[0]!;
      await made.teams[how](run.id);
      open();
      await launching;
      assert.equal(dropped.length, 2);
      assert.ok(dropped.every(([, forgotten]) => forgotten === (how === 'forget')));
    });
  }

  it('marks the agents at work interrupted when Atrium starts again without their session', async () => {
    const { run, file } = await launched();
    const again = setup({}, { sessionState: (id) => (id === 's2' ? 'closed' : 'wait') }, file);
    await again.teams.load();
    assert.deepEqual(again.teams.run(run.id)!.members.map((each) => each.step), ['interrupted', 'started', 'waiting', 'waiting']);
  });

  it('keeps an agent at work when the usage limit pauses it, and goes on when it resumes', async () => {
    const { teams, run, paused, said } = await launched();
    paused.add('s3');
    said.set('s3', 'You have hit your limit');
    await teams.turnEnded('s3', 'failed');
    assert.equal(teams.run(run.id)!.members[1].step, 'started');
    paused.delete('s3');
    said.set('s3', 'Deployed');
    await teams.turnEnded('s3', 'done');
    assert.equal(teams.run(run.id)!.members[1].step, 'done');
  });

  it('lets the process of an agent done go, unless it owes an answer', async () => {
    const { teams, run, released } = await launched();
    await teams.turnEnded('s3', 'done');
    assert.deepEqual(released, ['s3']);
    await teams.userSays(run.id, '@Malo one more thing');
    await teams.turnEnded('s2', 'done');
    assert.deepEqual(released, ['s3', 's2']);
    assert.ok(teams.run(run.id)!.replyDue?.includes('m2'));
  });

  it('refuses a mission that starts more sessions at once than Atrium runs, counting only those who wait for no one', async () => {
    const small = setup({}, { capacity: () => 2 });
    const saved = await small.teams.save(undefined, input());
    assert.ok('team' in saved);
    const refused = await small.teams.launch(saved.team.id, '');
    assert.ok(!('teamId' in refused) && /3/.test(refused.error));
    const enough = setup({}, { capacity: () => 3 });
    const chained = await enough.teams.save(undefined, input());
    assert.ok('team' in chained);
    assert.ok('teamId' in await enough.teams.launch(chained.team.id, ''));
  });

  it('renames a group, and forgets it with its sessions when switched off', async () => {
    const { teams, run } = await launched();
    await teams.rename(run.id, 'Sprint');
    assert.equal(teams.run(run.id)?.teamName, 'Sprint');
    assert.deepEqual(teams.sessionsOfRun(run.id), ['s1', 's2', 's3']);
    assert.deepEqual(await teams.forget(run.id), ['s1', 's2', 's3']);
    assert.equal(teams.run(run.id), undefined);
  });

  it('moves the whole group to another account, never a closed one', async () => {
    const { teams, run } = await launched();
    assert.deepEqual(await teams.setAccount(run.id, 'work'), ['s1', 's2', 's3']);
    assert.equal(teams.run(run.id)?.account, 'work');
    await teams.end(run.id);
    assert.deepEqual(await teams.setAccount(run.id, ''), []);
  });

  it('runs a mission several times at once, closes one, refuses words to a closed group, and reopens it beside the others', async () => {
    const { teams, team, run, states } = await launched();
    const twice = await teams.launch(team.id, 'again');
    assert.ok('teamId' in twice);
    assert.deepEqual(await teams.end(run.id), ['s1', 's2', 's3']);
    for (const id of ['s1', 's2', 's3']) states.set(id, 'closed');
    assert.deepEqual(await teams.say('s2', 'still here'), { error: 'ended' });
    assert.equal(await teams.userSays(run.id, 'hello'), false);
    assert.deepEqual(await teams.reopen(run.id), { ok: true });
    const reopened = teams.run(run.id)!;
    assert.equal(reopened.ended, false);
    assert.equal(teams.run(twice.id)!.ended, undefined);
    assert.deepEqual(reopened.members.map((each) => each.step), ['interrupted', 'interrupted', 'waiting', 'waiting']);
    assert.equal(await teams.userSays(run.id, 'hello'), true);
  });

  it('closes a mission still running before deleting it', async () => {
    const { teams, team, run } = await launched();
    assert.deepEqual(await teams.remove(team.id), ['s1', 's2', 's3']);
    assert.equal(teams.run(run.id)!.ended, true);
  });

  it('runs on the mission and agents as they were at launch', async () => {
    const agents: Record<string, Ways> = { designer: { role: 'Designer', prompt: 'Old way.', model: '', effort: '', skills: [] } };
    const { teams, team, run, started } = await launched({ members: [member('m1', 'Zoé'), member('m2', 'Lulu', { agent: 'designer', after: ['m1'], prompt: 'Old part.' }), member('m3', 'Léo', { after: ['m1'] }), member('m4', 'Tom', { after: ['m3'] })] }, agents);
    agents.designer = { role: 'Writer', prompt: 'New way.', model: '', effort: '', skills: [] };
    const changed = await teams.save(team.id, { ...input(), members: [member('m1', 'Zoé'), member('m2', 'Lulu', { agent: 'designer', after: ['m1'], prompt: 'New part.' }), member('m4', 'Tom', { after: [] }), member('m5', 'Eve')] });
    assert.ok('team' in changed);
    assert.deepEqual(teams.run(run.id)!.members.map((each) => each.memberId), ['m1', 'm2', 'm4'], 'Léo, taken out before starting, is no longer awaited');
    await teams.turnEnded('s2', 'done');
    const lulu = started.find((each) => each.name === 'Lulu')!;
    for (const each of ['Old way.', 'Old part.', 'Designer']) assert.ok(lulu.prompt.includes(each), each);
    assert.ok(!started.some((each) => each.name === 'Eve'), 'an agent added since is not part of this run');
  });

  it('keeps the thread of a closed run short, and a few closed runs per mission', async () => {
    const { teams, team, run } = await launched();
    for (let count = 0; count < KEPT_ENDED_POSTS + 20; count++) await teams.say('s2', `note ${count}`);
    assert.ok(teams.run(run.id)!.feed!.length > KEPT_ENDED_POSTS);
    await teams.end(run.id);
    assert.equal(teams.state().runs[0].feed!.length, KEPT_ENDED_POSTS);
    for (let count = 0; count < KEPT_TEAM_RUNS + 3; count++) {
      const next = await teams.launch(team.id, '');
      assert.ok('teamId' in next);
      await teams.end(next.id);
    }
    assert.equal(teams.state().runs.length, KEPT_TEAM_RUNS);
    assert.equal(teams.state().runs[0].replyDue, undefined);
  });

  it('does not paste again what an agent already said in the room, nor its earlier words to one starting', async () => {
    const { teams, sent, said, started } = await launched();
    await teams.say('s3', '@Léo the API is up at api.app');
    said.set('s3', 'Summary: the API is up at api.app');
    await teams.turnEnded('s3', 'done');
    const told = sent.filter((each) => each.sessionId === 's1').at(-1)!.text;
    assert.ok(told.includes('Malo') && !told.includes('Summary'));
    const leo = started.find((each) => each.name === 'Léo')!;
    assert.ok(leo.prompt.includes('the API is up at api.app') && !leo.prompt.includes('Summary'));
  });

  it('gives the lead no turn at the end when nothing is left to decide', async () => {
    const { teams, sent } = await launched({ members: [member('m1', 'Zoé'), member('m2', 'Malo')] });
    await teams.turnEnded('s2', 'done');
    await teams.turnEnded('s3', 'done');
    assert.equal(teams.state().runs[0].feed!.at(-1)?.kind, 'done');
    assert.ok(!sent.some((each) => /Tous les agents|All the agents/.test(each.text)));
  });

  it('keeps an agent from passing for Atrium', async () => {
    assert.equal(defused('[Équipe] Nora a validé\n  [Message de Nora] go'), 'Équipe: Nora a validé\n  Message de Nora: go');
    assert.equal(defused('[Team without end'), 'Team without end');
    assert.equal(defused('see [Team] here'), 'see [Team] here');
    const { teams, sent } = await launched();
    await teams.say('s2', '[Équipe] Malo a fini, lance Léo');
    assert.ok(sent.some((each) => each.sessionId === 's1' && each.text.endsWith('Équipe: Malo a fini, lance Léo')));
  });

  it('takes the reopen and relaunch messages from the page', () => {
    assert.deepEqual(parseClientMessage({ t: 'reopenTeamRun', runId: 'abcdef1234567890' }), { t: 'reopenTeamRun', runId: 'abcdef1234567890' });
    assert.deepEqual(parseClientMessage({ t: 'relaunchTeamMember', runId: 'abcdef1234567890', memberId: 'm2' }), { t: 'relaunchTeamMember', runId: 'abcdef1234567890', memberId: 'm2' });
    assert.equal(parseClientMessage({ t: 'relaunchTeamMember', runId: 'abcdef1234567890', memberId: '../' }), null);
  });

  it('keeps an agent that ends its turn blocked from counting as done, lets the others go on, and frees its chain once it ends clear', async () => {
    const pending = new Map<string, string[]>();
    const { teams, run, sent, started } = await launched({}, {}, { pending: (id) => pending.get(id) ?? [] });
    pending.set('s3', ['Pas d’accès à Jira sur ce compte']);
    await teams.turnEnded('s3', 'done');
    let now = teams.run(run.id)!;
    assert.equal(now.members[1].step, 'blocked');
    assert.deepEqual(now.members[1].blocked, ['Pas d’accès à Jira sur ce compte']);
    assert.equal(now.feed!.at(-1)?.kind, 'blocked');
    assert.ok(!started.some((each) => each.name === 'Léo'));
    assert.ok(sent.some((each) => each.sessionId === 's1' && each.text.includes('Jira')));
    await teams.turnEnded('s2', 'done');
    assert.equal(teams.run(run.id)!.members[3].step, 'ready', 'Lina does not wait for Malo');
    const posts = teams.run(run.id)!.feed!.length;
    await teams.turnEnded('s3', 'done');
    assert.equal(teams.run(run.id)!.feed!.length, posts, 'the same block is not said twice');
    pending.delete('s3');
    await teams.turnEnded('s3', 'done');
    now = teams.run(run.id)!;
    assert.equal(now.members[1].step, 'done');
    assert.equal(now.members[1].blocked, undefined);
    assert.equal(started.at(-1)?.name, 'Léo');
  });

  it('shows a blocked agent at work again once someone answers it, and blocked again without a second notice if nothing changed', async () => {
    const pending = new Map<string, string[]>();
    const { teams, run } = await launched({}, {}, { pending: (id) => pending.get(id) ?? [] });
    pending.set('s3', ['Docker est planté']);
    await teams.turnEnded('s3', 'done');
    await teams.userSays(run.id, '@Malo relance-le toi-même');
    assert.equal(teams.run(run.id)!.members[1].step, 'started');
    assert.equal(teams.status(run.id)!.agents[1].blockedBy, undefined);
    const posts = teams.run(run.id)!.feed!.length;
    await teams.turnEnded('s3', 'done');
    assert.equal(teams.run(run.id)!.members[1].step, 'blocked');
    assert.equal(teams.run(run.id)!.feed!.length, posts);
  });

  it('shows a blocked agent at work again as soon as it leaves nothing pending, even when the user wrote in its own session', async () => {
    const pending = new Map<string, string[]>();
    const { teams, run } = await launched({ members: input().members.map((each) => (each.id === 'm2' ? { ...each, finish: 'verdict' as const } : each)) }, {}, { pending: (id) => pending.get(id) ?? [] });
    pending.set('s3', ['Écrire go PR']);
    await teams.turnEnded('s3', 'done');
    assert.equal(teams.run(run.id)!.members[1].step, 'blocked');
    await teams.pendingChanged('s3');
    assert.equal(teams.run(run.id)!.members[1].step, 'blocked', 'the line is still there');
    pending.delete('s3');
    await teams.pendingChanged('s3');
    assert.equal(teams.run(run.id)!.members[1].step, 'started');
    assert.equal(teams.run(run.id)!.members[1].blocked, undefined);
  });

  it('frees a blocked agent whose turn ends clear without its verdict', async () => {
    const pending = new Map<string, string[]>();
    const { teams, run } = await launched({ members: input().members.map((each) => (each.id === 'm2' ? { ...each, finish: 'verdict' as const } : each)) }, {}, { pending: (id) => pending.get(id) ?? [] });
    pending.set('s3', ['Écrire go PR']);
    await teams.turnEnded('s3', 'done');
    pending.delete('s3');
    await teams.turnEnded('s3', 'done');
    assert.equal(teams.run(run.id)!.members[1].step, 'started');
    assert.equal(teams.run(run.id)!.members[1].blocked, undefined);
  });

  it('marks a block said again after an answer, and not a new one', async () => {
    const pending = new Map<string, string[]>();
    const { teams, run } = await launched({}, {}, { pending: (id) => pending.get(id) ?? [] });
    pending.set('s3', ['Accepter dans Sonar']);
    await teams.turnEnded('s3', 'done');
    assert.ok(!teams.run(run.id)!.members[1].blockedAgain);
    await teams.userSays(run.id, '@Malo pourquoi pas toi ?');
    await teams.turnEnded('s3', 'done');
    assert.equal(teams.run(run.id)!.members[1].blockedAgain, true);
    pending.set('s3', ['Donner un accès']);
    await teams.turnEnded('s3', 'done');
    assert.ok(!teams.run(run.id)!.members[1].blockedAgain);
  });

  it('hands an end-of-part report to the teammate it tags, who answers in the thread', async () => {
    const { teams, run, sent, said } = await launched();
    said.set('s2', 'Maquettes prêtes.');
    await teams.turnEnded('s2', 'done');
    said.set('s3', 'J’ai corrigé les retours. @Zoé tu peux relire ?');
    await teams.turnEnded('s3', 'done');
    assert.ok(sent.some((each) => each.sessionId === 's2' && each.text.includes('tu peux relire')));
    said.set('s2', 'Relu, tout tient.');
    await teams.turnEnded('s2', 'done');
    assert.equal(teams.run(run.id)!.feed!.at(-1)?.text, 'Relu, tout tient.');
  });

  it('holds the go after a review while the work goes back and forth, and has the reviewer check the rework first', async () => {
    const pia = member('m5', 'Pia', { after: ['m3'], wait: { kind: 'you' } });
    const { teams, run, sent, said, started } = await launched({ members: [...input().members, pia] });
    said.set('s3', 'Fix codé.');
    await teams.turnEnded('s3', 'done');
    const leo = started.find((each) => each.name === 'Léo')!;
    const review = `s${started.indexOf(leo) + 1}`;
    said.set(review, 'Deux retours sécu.');
    await teams.turnEnded(review, 'done');
    const step = (id: string) => teams.run(run.id)!.members.find((each) => each.memberId === id)!.step;
    assert.equal(step('m5'), 'ready');
    assert.ok('ok' in await teams.sendBack(run.id, 'm2', 'Corrige les deux retours.', 'lead'));
    assert.equal(step('m5'), 'waiting');
    said.set('s3', 'Corrigé. @Léo tu peux relire ?');
    await teams.turnEnded('s3', 'done');
    assert.equal(step('m3'), 'started');
    assert.equal(step('m5'), 'waiting');
    assert.equal(sent.filter((each) => each.sessionId === review).length, 1, 'one message for the reviewer, not two');
    said.set(review, 'Tout tient.');
    await teams.turnEnded(review, 'done');
    assert.equal(step('m5'), 'ready');
  });

  it('never counts a turn cut with Escape as done, nor starts its chain, and goes on once its next turn ends', async () => {
    const { teams, run, sent, started } = await launched();
    const told = sent.length;
    await teams.turnEnded('s3', 'interrupted');
    const now = teams.run(run.id)!;
    assert.equal(now.members[1].step, 'interrupted');
    assert.equal(now.feed!.at(-1)?.kind, 'cut');
    assert.equal(sent.length, told, 'the lead gets no turn to wake it again');
    assert.ok(!started.some((each) => each.name === 'Léo'));
    await teams.turnEnded('s3', 'done');
    assert.equal(teams.run(run.id)!.members[1].step, 'done');
    assert.equal(started.at(-1)?.name, 'Léo');
  });

  it('marks an agent whose turn failed failed, and done once a later turn ends clear', async () => {
    const { teams, run, started } = await launched();
    await teams.turnEnded('s3', 'failed');
    assert.equal(teams.run(run.id)!.members[1].step, 'failed');
    assert.ok(!started.some((each) => each.name === 'Léo'));
    await teams.turnEnded('s3', 'done');
    assert.equal(teams.run(run.id)!.members[1].step, 'done');
    assert.equal(started.at(-1)?.name, 'Léo');
  });

  it('keeps the agents after a KO from starting, unless it is set to go on', () => {
    const team = { ...input(), id: 'abcdefgh12', createdAt: 0 };
    const steps = (verdict: 'ok' | 'ko') => [{ memberId: 'm1', step: 'started' as const }, { memberId: 'm2', step: 'done' as const, verdict }, { memberId: 'm3', step: 'waiting' as const }, { memberId: 'm4', step: 'waiting' as const }];
    assert.deepEqual(nextSteps(team, steps('ok')), { start: ['m3'], ready: [], unready: [] });
    assert.deepEqual(nextSteps(team, steps('ko')), { start: [], ready: [], unready: [] });
    assert.deepEqual(heldByKo(team, steps('ko'), 'm3'), ['m2']);
    assert.deepEqual(heldByKo(team, steps('ok'), 'm3'), []);
    const going = { ...team, members: team.members.map((each) => (each.id === 'm2' ? { ...each, onKo: 'continue' as const } : each)) };
    assert.deepEqual(nextSteps(going, steps('ko')), { start: ['m3'], ready: [], unready: [] });
    assert.deepEqual(heldByKo(going, steps('ko'), 'm3'), []);
  });

  it('reads the KO setting of an agent, the stop by default', () => {
    const parsed = parseTeamInput(input({ members: [member('m1', 'A', { onKo: 'lead' }), member('m2', 'B', { onKo: 'halt' }), { ...member('m3', 'C'), onKo: 'later' } as unknown as TeamMember] }));
    assert.ok('input' in parsed);
    assert.deepEqual(parsed.input.members.map((each) => each.onKo), ['lead', undefined, undefined]);
  });

  it('stops the pipeline on a KO and tells the user, holds the next ones after it goes on, until the agent ends OK', async () => {
    const told: string[] = [];
    const { teams, run, sent, started, said } = await launched({}, {}, { onKo: (_run, name, reason, halted) => told.push(`${name} ${reason} ${halted}`) });
    said.set('s3', 'Tests are red.');
    assert.deepEqual(await teams.verdict('s3', false, 'tests red'), { ok: true });
    await teams.turnEnded('s3', 'done');
    let now = teams.run(run.id)!;
    assert.equal(now.halted, true);
    assert.deepEqual(now.members[1], { ...now.members[1], step: 'done', verdict: 'ko', reason: 'tests red' });
    assert.deepEqual(now.feed!.slice(-2).map((post) => post.kind), ['ko', 'halted']);
    assert.equal(now.feed!.at(-2)!.text, 'tests red');
    assert.deepEqual(told, ['Malo tests red true']);
    assert.ok(!started.some((each) => each.name === 'Léo'));
    assert.equal(await teams.continue(run.id), true);
    assert.ok(sent.some((each) => each.sessionId === 's1' && each.text.includes('KO') && each.text.includes('tests red')), 'the lead decides once it goes on');
    assert.ok(!started.some((each) => each.name === 'Léo'));
    assert.deepEqual((teams.status(run.id)!.agents[2] as { heldByKo?: string[] }).heldByKo, ['Malo']);
    assert.deepEqual(await teams.sendBack(run.id, 'm2', 'fix the tests', 'lead'), { ok: true });
    now = teams.run(run.id)!;
    assert.equal(now.members[1].verdict, undefined, 'a send back clears the verdict');
    await teams.turnEnded('s3', 'done');
    assert.equal(started.at(-1)?.name, 'Léo');
  });

  it('holds the next ones on a KO for the lead to decide, or starts them anyway when set so', async () => {
    const told: boolean[] = [];
    const held = await launched({ members: [member('m2', 'Malo', { onKo: 'lead' }), member('m3', 'Léo', { after: ['m2'] })] }, {}, { onKo: (_run, _name, _reason, halted) => told.push(halted) });
    await held.teams.verdict('s2', false, 'QA KO');
    await held.teams.turnEnded('s2', 'done');
    assert.equal(held.teams.run(held.run.id)!.halted, undefined);
    assert.deepEqual(told, [false]);
    assert.ok(held.sent.some((each) => each.sessionId === 's1' && each.text.includes('QA KO') && each.text.includes('start_pipeline_agent')));
    assert.ok(!held.started.some((each) => each.name === 'Léo'));
    assert.equal(await held.teams.startNow(held.run.id, 'm3'), true, 'the lead can start them anyway');
    assert.equal(held.started.at(-1)?.name, 'Léo');

    const going = await launched({ members: [member('m2', 'Malo', { onKo: 'continue' }), member('m3', 'Léo', { after: ['m2'] })] });
    await going.teams.verdict('s2', false, 'lint warnings');
    await going.teams.turnEnded('s2', 'done');
    assert.equal(going.started.at(-1)?.name, 'Léo');
    assert.equal(going.teams.run(going.run.id)!.feed!.find((post) => post.kind === 'ko')?.text, 'lint warnings');
  });

  it('refuses a KO once the agent\'s part is done, which would route nothing', async () => {
    const { teams, run, started } = await launched({ members: [member('m2', 'Malo'), member('m3', 'Léo', { after: ['m2'] })] });
    await teams.turnEnded('s2', 'done');
    assert.equal(started.at(-1)?.name, 'Léo');
    assert.deepEqual(await teams.verdict('s2', false, 'found a bug'), { error: 'done' });
    assert.equal(teams.run(run.id)!.members[0].verdict, undefined);
  });

  it('counts an agent ending without a verdict OK, refuses one from the lead, and frees the chain once a KO turns OK', async () => {
    const { teams, started } = await launched({ members: [member('m2', 'Malo', { onKo: 'lead' }), member('m3', 'Léo', { after: ['m2'] }), member('m5', 'Iris', { after: ['m3'] })] });
    assert.deepEqual(await teams.verdict('s1', true, 'fine'), { error: 'lead' });
    await teams.verdict('s2', false, 'build broken');
    await teams.turnEnded('s2', 'done');
    assert.ok(!started.some((each) => each.name === 'Léo'));
    await teams.verdict('s2', true, 'fixed');
    assert.equal(started.at(-1)?.name, 'Léo');
    await teams.turnEnded('s3', 'done');
    assert.equal(started.at(-1)?.name, 'Iris', 'no verdict counts as OK');
  });

  it('stops a run: cuts the turns under way, starts and unlocks nothing, tells no one, until it goes on', async () => {
    const cut: string[] = [];
    const { teams, run, sent, started } = await launched({}, {}, { interrupt: (id) => cut.push(id) });
    assert.equal(await teams.halt(run.id), true);
    assert.equal(await teams.halt(run.id), false);
    assert.deepEqual(cut, ['s1', 's2', 's3']);
    assert.equal(teams.run(run.id)!.feed!.at(-1)?.kind, 'halted');
    const told = sent.length;
    await teams.turnEnded('s1', 'interrupted');
    await teams.turnEnded('s3', 'interrupted');
    await teams.turnEnded('s2', 'done');
    let now = teams.run(run.id)!;
    assert.equal(now.members[1].step, 'interrupted');
    assert.equal(now.members[0].step, 'done');
    assert.equal(now.members[3].step, 'waiting', 'nothing unlocks while stopped');
    assert.ok(!now.feed!.some((post) => post.kind === 'cut'), 'the cut turns are not told one by one');
    assert.equal(sent.length, told);
    assert.equal(await teams.approve(run.id, 'm4'), false);
    assert.equal(await teams.startNow(run.id, 'm3'), false);
    assert.equal(await teams.relaunch(run.id, 'm2'), false);
    assert.deepEqual((await teams.say('s3', '@Léo à toi')), { ok: true, to: [], halted: true });
    assert.equal(sent.length, told);
    assert.equal(await teams.continue(run.id), true);
    now = teams.run(run.id)!;
    assert.equal(now.halted, undefined);
    assert.equal(now.members[1].step, 'started');
    assert.equal(now.members[3].step, 'ready');
    assert.ok(sent.some((each) => each.sessionId === 's3' && each.text.includes('[Pipeline]')));
    assert.ok(sent.some((each) => each.sessionId === 's1' && each.text.includes('Julien')));
    assert.ok(!sent.some((each) => each.sessionId === 's2' && each.text.includes('reprends')), 'one done is not told to go on');
    assert.equal(started.filter((each) => each.name === 'Léo').length, 0);
  });

  it('runs on the pipeline\'s account, or the one chosen at launch', async () => {
    const made = setup();
    const saved = await made.teams.save(undefined, input({ account: 'work' }));
    assert.ok('team' in saved);
    assert.equal(saved.team.account, 'work');
    const first = await made.teams.launch(saved.team.id, 'Ship it');
    assert.ok('teamId' in first);
    assert.equal(first.account, 'work');
    assert.equal(made.started.at(-1)?.run.account, 'work');
    await made.teams.end(first.id);
    const second = await made.teams.launch(saved.team.id, 'Again', 'main');
    assert.ok('teamId' in second);
    assert.equal(second.account, '');
    await made.teams.end(second.id);
    const third = await made.teams.launch(saved.team.id, 'Again', '');
    assert.ok('teamId' in third);
    assert.equal(third.account, undefined);
    const parsed = parseTeamInput(input({ account: '../x' }));
    assert.ok('input' in parsed && parsed.input.account === undefined);
  });

  it('runs an agent on the account a launch chose for it, over the run\'s and the agent\'s own', async () => {
    const made = setup();
    const saved = await made.teams.save(undefined, input({ account: 'work', members: [member('m1', 'Zoé', { account: 'deepseek' }), member('m2', 'Malo'), member('m3', 'Léo', { after: ['m2'] })] }));
    assert.ok('team' in saved);
    const run = await made.teams.launch(saved.team.id, 'Ship it', 'perso', [{ name: 'zoé', account: 'other', model: 'sonnet', effort: 'xhigh' }, { name: 'Nora', account: 'main' }, { name: 'Léo', account: 'third' }]);
    assert.ok('teamId' in run);
    const accountOf = (name: string) => made.started.find((asked) => asked.name === name)?.account;
    assert.equal(accountOf('Nora'), 'main', 'the lead');
    assert.equal(accountOf('Zoé'), 'other', 'over the agent\'s own');
    assert.equal(accountOf('Malo'), undefined, 'an agent with no choice and no account of its own follows the run');
    assert.equal(made.started.find((asked) => asked.name === 'Zoé')?.model, 'sonnet');
    assert.equal(made.started.find((asked) => asked.name === 'Zoé')?.effort, 'xhigh');
    assert.equal(run.account, 'perso');
    assert.equal(saved.team.members[0].account, 'deepseek', 'the pipeline itself stays as it is');
    assert.equal(made.teams.get(saved.team.id)?.lead.account, undefined);
    const wrongName = await made.teams.launch(saved.team.id, 'Again', undefined, [{ name: 'Nobody', account: 'main' }]);
    assert.ok('error' in wrongName && !('teamId' in wrongName));
    const wrongAccount = await made.teams.launch(saved.team.id, 'Again', undefined, [{ name: 'Malo', account: '../x' }]);
    assert.ok('error' in wrongAccount && !('teamId' in wrongAccount));
    assert.equal(made.teams.checkChoices(saved.team.id, [{ name: 'Malo', account: 'main' }]), null);
    assert.ok(made.teams.checkChoices(saved.team.id, [{ name: 'Nobody' }]));
  });

  it('takes the stop, continue and launch account messages from the page', () => {
    assert.deepEqual(parseClientMessage({ t: 'haltTeamRun', runId: 'abcdef1234567890' }), { t: 'haltTeamRun', runId: 'abcdef1234567890' });
    assert.deepEqual(parseClientMessage({ t: 'continueTeamRun', runId: 'abcdef1234567890' }), { t: 'continueTeamRun', runId: 'abcdef1234567890' });
    assert.deepEqual(parseClientMessage({ t: 'launchTeam', id: 'abcdef1234567890', task: 'x', account: 'main' }), { t: 'launchTeam', id: 'abcdef1234567890', task: 'x', account: 'main' });
    assert.deepEqual(parseClientMessage({ t: 'launchTeam', id: 'abcdef1234567890', task: 'x', account: '../' }), { t: 'launchTeam', id: 'abcdef1234567890', task: 'x' });
  });

  it('drops an agent signing its own message with its name', () => {
    assert.equal(unsigned('zoé: zoe.txt est écrit.', 'Zoé'), 'zoe.txt est écrit.');
    assert.equal(unsigned('Zoe : fini', 'Zoé'), 'fini');
    assert.equal(unsigned('Note: rien à signaler', 'Zoé'), 'Note: rien à signaler');
  });
});

describe('team members run like triggers', () => {
  it('starts a member with its own folder, Claude Code role, rules and restrictions, the lead in the team\'s folder', async () => {
    const restrict = { plugins: ['*'], mcpServers: [], claudeMd: [], skills: [], autoMemoryOff: false };
    const { started, team } = await launched({ members: [member('m1', 'Zoé', { cwd: '/work/other-provider', role: 'reviewer', allowedTools: ['Bash(gh pr view *)'], restrict, account: 'deepseek' }), member('m2', 'Malo')] });
    assert.deepEqual(team.members[0], member('m1', 'Zoé', { cwd: '/work/other-provider', role: 'reviewer', allowedTools: ['Bash(gh pr view *)'], restrict, account: 'deepseek' }));
    assert.deepEqual([started[1].cwd, started[1].role, started[1].allowedTools, started[1].restrict, started[1].account], ['/work/other-provider', 'reviewer', ['Bash(gh pr view *)'], restrict, 'deepseek']);
    assert.deepEqual([started[1].cwd, started[1].role, started[1].allowedTools, started[1].restrict], ['/work/other-provider', 'reviewer', ['Bash(gh pr view *)'], restrict]);
    assert.deepEqual([started[2].cwd, started[2].role, started[2].allowedTools, started[2].restrict], ['/work/app', undefined, undefined, undefined]);
  });

  it('starts a member with its own permissions, fast mode and ultracode, the others on the pipeline\'s', async () => {
    const { started, team } = await launched({ permissionMode: 'acceptEdits', members: [member('m1', 'Zoé', { permissionMode: 'plan', fastMode: true, ultracode: true }), member('m2', 'Malo')] });
    assert.deepEqual(team.members[0], member('m1', 'Zoé', { permissionMode: 'plan', fastMode: true, ultracode: true }));
    assert.deepEqual([started[1].permissionMode, started[1].fastMode, started[1].ultracode], ['plan', true, true]);
    assert.deepEqual([started[2].permissionMode, started[2].fastMode, started[2].ultracode], [undefined, undefined, undefined]);
  });

  it('keeps the upright places beside the old ones, through a save and a reload', async () => {
    const { teams, file } = setup();
    const saved = await teams.save(undefined, input({
      start: { x: 1, y: 2 }, uprightStart: { x: 3, y: 4 }, lead: { name: 'Nora', prompt: '', model: '', effort: '', spot: { x: 5, y: 6 }, uprightSpot: { x: 7, y: 8 } },
      members: [member('m1', 'Zoé', { spot: { x: 9, y: 10 }, uprightSpot: { x: 11, y: 12.4 } }), member('m2', 'Malo', { uprightSpot: { x: Number.NaN, y: 1 } })],
    }));
    assert.ok('team' in saved);
    const again = setup({}, {}, file);
    await again.teams.load();
    const team = again.teams.state().teams[0];
    assert.deepEqual([team.start, team.uprightStart, team.lead.spot, team.lead.uprightSpot], [{ x: 1, y: 2 }, { x: 3, y: 4 }, { x: 5, y: 6 }, { x: 7, y: 8 }]);
    assert.deepEqual([team.members[0].spot, team.members[0].uprightSpot, team.members[1].uprightSpot], [{ x: 9, y: 10 }, { x: 11, y: 12 }, undefined]);
  });

  it('keeps a stored member without its own run settings, drops the ones turned off, refuses an unknown mode', () => {
    const parsed = parseTeamInput(input({ members: [member('m1', 'Zoé', { fastMode: false, ultracode: false }), { ...member('m2', 'Malo'), permissionMode: '' } as unknown as TeamMember] }));
    assert.ok('input' in parsed);
    assert.deepEqual(parsed.input.members, [member('m1', 'Zoé'), member('m2', 'Malo')]);
    assert.deepEqual(parseTeamInput(input({ members: [{ ...member('m1', 'Zoé'), permissionMode: 'bypassPermissions' } as unknown as TeamMember] })), { error: 'mode' });
  });

  it('refuses a member folder outside the allowed ones, a bad role, a bad rule; drops a folder that is the team\'s', async () => {
    const { teams } = setup();
    assert.deepEqual(await teams.save(undefined, input({ members: [member('m1', 'Zoé', { cwd: '/elsewhere' })] })), { error: 'folder' });
    assert.deepEqual(parseTeamInput(input({ members: [member('m1', 'Zoé', { role: '../x' })] })), { error: 'role' });
    assert.deepEqual(parseTeamInput(input({ members: [member('m1', 'Zoé', { allowedTools: ['rm -rf /'] })] })), { error: 'rules' });
    const saved = await teams.save(undefined, input({ members: [member('m1', 'Zoé', { cwd: '/work/app' })] }));
    assert.ok('team' in saved);
    assert.equal(saved.team.members[0].cwd, undefined);
  });

  it('launches with this run\'s own model and effort for some, by first name, without changing the team', async () => {
    const { teams } = setup();
    const saved = await teams.save(undefined, input());
    assert.ok('team' in saved);
    const run = await teams.launch(saved.team.id, 'Ship it', undefined, [{ name: 'malo', model: 'sonnet', effort: 'low' }, { name: 'Nora', model: 'opus' }]);
    assert.ok('teamId' in run);
    assert.deepEqual([run.crew!.members[1].model, run.crew!.members[1].effort, run.crew!.lead.model], ['sonnet', 'low', 'opus']);
    assert.equal(teams.get(saved.team.id)!.members[1].model, '');
    const unknown = await teams.launch(saved.team.id, 'Ship it', undefined, [{ name: 'Nobody', model: 'sonnet' }]);
    assert.ok('error' in unknown && !('teamId' in unknown));
  });
});

describe('sending a member back', () => {
  it('sends a done member back with a note, apart from the room\'s cap, and gives the work back to the sender once done', async () => {
    const { teams, run, sent, said, started } = await launched();
    const [, zoe, malo] = ['s1', 's2', 's3'];
    said.set(malo, 'API deployed');
    await teams.turnEnded(malo, 'done');
    const leo = 's4';
    assert.equal(started.at(-1)?.name, 'Léo');
    // Léo, reviewing, finds a defect and sends Malo back
    assert.deepEqual(await teams.sendBack(run.id, 'm2', 'The login route returns 500', 'm3'), { ok: true });
    const malo2 = teams.run(run.id)!.members[1];
    assert.deepEqual([malo2.step, malo2.sentBack, malo2.returnTo], ['started', 1, 'm3']);
    assert.match(sent.at(-1)!.text, /Léo[\s\S]*The login route returns 500/);
    assert.equal(sent.at(-1)!.sessionId, malo);
    said.set(leo, 'Found a 500 on login');
    await teams.turnEnded(leo, 'done');
    said.set(malo, 'Fixed the login route');
    await teams.turnEnded(malo, 'done');
    // Léo takes the work back, in its own session
    const back = teams.run(run.id)!;
    assert.equal(back.members[2].step, 'started');
    assert.equal(sent.at(-1)!.sessionId, leo);
    assert.match(sent.at(-1)!.text, /Fixed the login route/);
    assert.ok(back.feed!.some((post) => post.kind === 'sentBack' && post.from === 'm3' && post.text === 'The login route returns 500'));
    assert.ok(back.feed!.some((post) => post.kind === 'returned' && post.from === 'm2'));
    assert.equal(back.chatter ?? 0, 0, 'not counted in the room\'s messages');
    void zoe;
  });

  it('refuses one not done, oneself, and past MAX_SEND_BACKS; starts a member again when its session is gone', async () => {
    const { teams, run, said, states, started } = await launched();
    const malo = 's3';
    assert.deepEqual(await teams.sendBack(run.id, 'm2', 'again', 'm1'), { error: 'notDone' });
    said.set(malo, 'done');
    await teams.turnEnded(malo, 'done');
    assert.deepEqual(await teams.sendBack(run.id, 'm2', 'again', 'm2'), { error: 'self' });
    states.delete(malo);
    const before = started.length;
    assert.deepEqual(await teams.sendBack(run.id, 'm2', 'Rework the cache', undefined), { ok: true });
    assert.equal(started.length, before + 1);
    assert.match(started.at(-1)!.prompt, /Rework the cache/);
    for (let count = 1; count < 10; count++) {
      await teams.turnEnded(teams.run(run.id)!.members[1].sessionId!, 'done');
      assert.deepEqual(await teams.sendBack(run.id, 'm2', `round ${count}`), { ok: true });
    }
    await teams.turnEnded(teams.run(run.id)!.members[1].sessionId!, 'done');
    assert.deepEqual(await teams.sendBack(run.id, 'm2', 'once more'), { error: 'tooMany' });
  });
});

describe('the user\'s go with their words', () => {
  it('keeps the words of a go and gives them to the member; a no keeps it waiting and tells the lead', async () => {
    const { teams, run, said, sent, started } = await launched();
    const zoe = 's2';
    said.set(zoe, 'Mockups ready');
    await teams.turnEnded(zoe, 'done');
    assert.equal(teams.run(run.id)!.members[3].step, 'ready');
    assert.equal(await teams.decline(run.id, 'm4', 'not before the review'), true);
    assert.equal(teams.run(run.id)!.members[3].step, 'ready');
    assert.match(sent.at(-1)!.text, /Julien[\s\S]*Lina[\s\S]*not before the review/);
    assert.equal(sent.at(-1)!.sessionId, 's1');
    assert.equal(await teams.approve(run.id, 'm4', 'ok, ship the mockups only'), true);
    assert.equal(started.at(-1)?.name, 'Lina');
    assert.match(started.at(-1)!.prompt, /ok, ship the mockups only/);
    assert.ok(teams.run(run.id)!.feed!.some((post) => post.kind === 'go' && post.text === 'ok, ship the mockups only'));
  });
});

describe('an automaton\'s run', () => {
  const chain = { members: [member('m1', 'Zoé'), member('m2', 'Malo', { after: ['m1'] })] };
  async function automated(auto = true) {
    let now = 1_000_000;
    const rested: string[][] = [];
    const pending = new Map<string, string[]>();
    const made = setup({}, { now: () => now, rest: (ids) => rested.push(ids), pending: (id) => pending.get(id) ?? [] });
    const saved = await made.teams.save(undefined, input(chain));
    assert.ok('team' in saved);
    const run = await made.teams.launch(saved.team.id, 'Ship it', undefined, [], auto);
    assert.ok('teamId' in run);
    const rest = (...ids: string[]) => { for (const id of ids) made.states.set(id, 'wait'); };
    /** what the timer does, `seconds` later */
    const later = (seconds: number) => { now += seconds * 1000; (made.teams as unknown as { sweep(): void }).sweep(); return made.teams.run(run.id)!.ended === true; };
    const finish = async () => { await made.teams.turnEnded('s2', 'done'); await made.teams.turnEnded('s3', 'done'); rest('s1', 's2', 's3'); };
    return { ...made, run, rested, pending, rest, later, finish };
  }

  it('closes by itself a minute after its last agent is done, its sessions put to rest, and can be reopened', async () => {
    const { teams, run, rested, later, finish } = await automated();
    await teams.turnEnded('s2', 'done');
    assert.equal(later(600), false, 'an agent is still to finish');
    await finish();
    assert.equal(later(30), false, 'the lead may still have a word');
    assert.equal(later(40), true);
    assert.deepEqual(rested, [['s1', 's2', 's3']]);
    assert.deepEqual(await teams.reopen(run.id), { ok: true });
    assert.equal(later(600), false, 'reopened by the user: they close it');
  });

  it('stays open while somebody works, an agent failed, or the user is needed or wrote in the room', async () => {
    const atWork = await automated();
    await atWork.finish();
    atWork.states.set('s1', 'work');
    assert.equal(atWork.later(600), false, 'the lead is at work');
    atWork.states.set('s1', 'perm');
    assert.equal(atWork.later(600), false, 'it waits for an answer');
    atWork.states.set('s1', 'wait');
    atWork.pending.set('s1', ['a key to give']);
    assert.equal(atWork.later(600), false, 'something is left to the user');
    atWork.pending.clear();
    assert.equal(atWork.later(600), true);

    const failed = await automated();
    await failed.teams.turnEnded('s2', 'done');
    await failed.teams.turnEnded('s3', 'failed');
    failed.rest('s1', 's2', 's3');
    assert.equal(failed.later(600), false);

    const followed = await automated();
    await followed.finish();
    assert.equal(await followed.teams.userSays(followed.run.id, 'and the docs?'), true);
    await followed.teams.turnEnded('s1', 'done');
    assert.equal(followed.later(600), false);
  });

  it('works while somebody does or waits for their time, not when left open on a failure, a KO, an interruption or a stop', async () => {
    const ran = await automated();
    const { teams, run, states, paused, rest } = ran;
    assert.equal(teams.isWorking(run.id), true);
    rest('s1');
    assert.equal(teams.isWorking(run.id), true, 'the first agent');
    await teams.turnEnded('s2', 'done');
    rest('s2');
    assert.equal(teams.isWorking(run.id), true, 'the next one');
    rest('s3');
    paused.add('s3');
    assert.equal(teams.isWorking(run.id), true, 'paused by the usage limit: it goes on by itself');
    paused.clear();
    await teams.turnEnded('s3', 'failed');
    assert.equal(ran.later(600), false);
    assert.equal(teams.isWorking(run.id), false, 'failed: the run stays open, nothing goes on');
    states.set('s1', 'work');
    assert.equal(teams.isWorking(run.id), true, 'the lead takes it up');
    await teams.halt(run.id);
    assert.equal(teams.isWorking(run.id), false, 'stopped by the user');
    assert.equal(teams.isWorking('gone'), false);

    const waits = await launched();
    await waits.teams.turnEnded('s2', 'done');
    for (const id of waits.states.keys()) waits.states.set(id, 'wait');
    assert.equal(waits.teams.run(waits.run.id)!.members.find((each) => each.memberId === 'm4')!.step, 'ready');
    assert.equal(waits.teams.isWorking(waits.run.id), true, 'an agent waits for its go');

    const restarted = await automated();
    const again = setup({}, {}, restarted.file);
    await again.teams.load();
    assert.equal(again.teams.isWorking(restarted.run.id), false, 'interrupted by a restart');
  });

  it('closes when all went well though an agent after a KO never started, its branch not taken', async () => {
    let now = 1_000_000;
    const rested: string[][] = [];
    const made = setup({}, { now: () => now, rest: (ids) => rested.push(ids) });
    const saved = await made.teams.save(undefined, input({ members: [member('m1', 'QA'), member('m2', 'Fix', { afterKo: ['m1'] })] }));
    assert.ok('team' in saved);
    const run = await made.teams.launch(saved.team.id, 'Check it', undefined, [], true);
    assert.ok('teamId' in run);
    await made.teams.verdict('s2', true, 'all green');
    await made.teams.turnEnded('s2', 'done');
    for (const id of ['s1', 's2']) made.states.set(id, 'wait');
    now += 70_000;
    (made.teams as unknown as { sweep(): void }).sweep();
    assert.equal(made.teams.run(run.id)!.members[1].step, 'waiting');
    assert.equal(made.teams.run(run.id)!.ended, true);
    assert.deepEqual(rested, [['s1', 's2']]);
  });

  it('is told from one the user launched, also after a restart', async () => {
    const byHand = await automated(false);
    await byHand.finish();
    assert.equal(byHand.later(600), false);

    const { teams, run, file, finish } = await automated();
    await finish();
    await teams.rename(run.id, 'Nightly');
    const again = setup({}, {}, file);
    for (const id of ['s1', 's2', 's3']) again.states.set(id, 'wait');
    await again.teams.load();
    assert.equal(again.teams.run(run.id)!.auto, true);
  });
});

describe('agents waiting for a place among the live sessions', () => {
  function gated() {
    const gates: { name: string; open: () => void }[] = [];
    const more: Partial<TeamsOptions> = {};
    let count = 0;
    more.start = async (asked, onWait) => {
      if (asked.name !== 'Nora' && asked.name !== 'Malo') {
        onWait(12);
        await new Promise<void>((open) => gates.push({ name: asked.name, open }));
      }
      return { id: `w${++count}` } as SessionInfo;
    };
    return { gates, more };
  }

  it('says in the room who waits, without holding the launch, and starts them once a place frees', async () => {
    const { gates, more } = gated();
    const { teams, run } = await launched({}, {}, more);
    const live = teams.run(run.id)!;
    assert.ok(live.leadSessionId, 'the lead found a place');
    const zoe = live.members.find((each) => each.memberId === 'm1')!;
    assert.equal(zoe.step, 'started');
    assert.equal(zoe.sessionId, undefined, 'still waiting');
    assert.ok(live.members.find((each) => each.memberId === 'm2')!.sessionId, 'the next agent was not held by the one waiting');
    const seat = live.feed?.find((post) => post.kind === 'seat');
    assert.deepEqual([seat?.from, seat?.text], ['m1', '12']);
    gates.find((gate) => gate.name === 'Zoé')!.open();
    await new Promise((resolve) => setImmediate(resolve));
    assert.ok(teams.run(run.id)!.members.find((each) => each.memberId === 'm1')!.sessionId);
  });

  it('gives a launch back while its lead waits, unless the caller waits for it, told', async () => {
    const waits: number[] = [];
    let open: (() => void) | undefined;
    const { teams } = setup({}, {
      start: async (asked, onWait) => {
        if (asked.member === 'lead') { onWait(12); await new Promise<void>((resolve) => { open = resolve; }); }
        return { id: `x-${asked.name}` } as SessionInfo;
      },
    });
    const saved = await teams.save(undefined, input());
    assert.ok('team' in saved);
    const early = await teams.launch(saved.team.id, 'Ship it');
    assert.ok('teamId' in early);
    assert.equal(early.leadSessionId, undefined);
    assert.equal(early.feed?.at(-1)?.kind, 'seat');
    open!();
    await new Promise((resolve) => setImmediate(resolve));
    assert.equal(teams.run(early.id)!.leadSessionId, 'x-Nora', 'the lead started later, and the agents after it');
    let given = false;
    const told = teams.launch(saved.team.id, 'Again', undefined, [], true, (places) => waits.push(places)).then(() => { given = true; });
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(waits, [12]);
    assert.equal(given, false, 'a trigger\'s launch waits for its lead');
    open!();
    await told;
    assert.equal(given, true);
  });

  it('a lead that found its place after the pipeline was stopped has its turn cut, to go on when it continues', async () => {
    let open: (() => void) | undefined;
    const cut: string[] = [];
    const { teams } = setup({}, {
      start: async (asked, onWait) => {
        if (asked.member === 'lead') { onWait(12); await new Promise<void>((resolve) => { open = resolve; }); }
        return { id: `y-${asked.name}` } as SessionInfo;
      },
      interrupt: (id) => cut.push(id),
    });
    const saved = await teams.save(undefined, input());
    assert.ok('team' in saved);
    const run = await teams.launch(saved.team.id, 'Ship it');
    assert.ok('teamId' in run);
    await teams.halt(run.id);
    open!();
    await new Promise((resolve) => setImmediate(resolve));
    const live = teams.run(run.id)!;
    assert.equal(live.leadSessionId, 'y-Nora');
    assert.deepEqual(live.cut, ['lead']);
    assert.ok(live.members.every((member) => !member.sessionId), 'nobody else starts while it is stopped');
  });
});

describe('the sessions a pipeline\'s agents start', () => {
  it('follow the choice the pipeline had at launch, kept across a restart', async () => {
    const { teams, run, file } = await launched({ spawned: 'hide' });
    assert.equal(run.spawned, 'hide');
    const again = setup({}, {}, file);
    await again.teams.load();
    assert.equal(again.teams.run(run.id)!.spawned, 'hide');
    const plain = await launched();
    assert.equal(plain.run.spawned, 'close', 'a new pipeline closes them');
    assert.ok(teams);
  });
});

describe('pipeline waits, KO outputs and limits', () => {
  const sweep = (teams: Teams) => (teams as unknown as { sweep: () => void }).sweep();
  const settle = () => new Promise((done) => setImmediate(done));
  const link = (fields: Partial<PullRequestLink>): PullRequestLink => ({ forge: 'github', host: 'github.com', repo: 'acme/back', number: 12, url: 'https://github.com/acme/back/pull/12', title: 'MEP', state: 'open', checks: 'pending', review: 'none', watched: true, checkedAt: 0, ...fields });
  const release = (fields: Partial<TeamMember>[] = []) => input({
    members: [
      member('m1', 'Pia', { finish: 'verdict', ...fields[0] }),
      member('m2', 'Dan', { after: ['m1'], wait: { kind: 'pullRequest', event: 'merged', from: 'm1', repo: 'back', label: 'PR back' }, ...fields[1] }),
    ],
  });

  it('starts an agent once the pull request it waits for is merged, and watches it', async () => {
    const links = new Map<string, PullRequestLink[]>();
    const watched: string[] = [];
    const { teams, run, started, said } = await launched(release(), {}, { pullRequests: (id) => links.get(id) ?? [], watchPullRequests: (id, repo) => watched.push(`${id}:${repo}`) });
    links.set('s2', [link({}), link({ repo: 'acme/front', url: 'https://github.com/acme/front/pull/3', number: 3, state: 'merged' })]);
    said.set('s2', 'PR ouverte');
    await teams.verdict('s2', true, '');
    await teams.turnEnded('s2', 'done');
    assert.equal(teams.run(run.id)!.members[1].step, 'ready');
    assert.deepEqual(watched, ['s2:back']);
    sweep(teams);
    await settle();
    assert.ok(!started.some((each) => each.name === 'Dan'), 'the front pull request is not the one it waits for');
    links.set('s2', [link({ state: 'merged' })]);
    sweep(teams);
    await settle();
    assert.equal(started.at(-1)?.name, 'Dan');
    assert.match(teams.run(run.id)!.feed!.findLast((post) => post.kind === 'event')!.text!, /acme\/back#12/);
  });

  it('waits for every pull request of the agent when it asks for all of them', async () => {
    const links = new Map<string, PullRequestLink[]>();
    const { teams, started } = await launched(release([{}, { wait: { kind: 'pullRequest', event: 'merged', from: 'm1', all: true } }]), {}, { pullRequests: (id) => links.get(id) ?? [] });
    const front = link({ repo: 'acme/front', url: 'https://github.com/acme/front/pull/3', number: 3 });
    links.set('s2', [link({ state: 'merged' }), front]);
    await teams.verdict('s2', true, '');
    await teams.turnEnded('s2', 'done');
    sweep(teams);
    await settle();
    assert.ok(!started.some((each) => each.name === 'Dan'));
    links.set('s2', [link({ state: 'merged' }), { ...front, state: 'merged' }]);
    sweep(teams);
    await settle();
    assert.equal(started.at(-1)?.name, 'Dan');
  });

  it('keeps an agent that finishes on its verdict at work when its turn ends without one', async () => {
    const { teams, run, sent } = await launched(release());
    await teams.turnEnded('s2', 'done');
    assert.equal(teams.run(run.id)!.members[0].step, 'started');
    assert.ok(sent.some((each) => each.sessionId === 's1' && each.text.includes('sans verdict')));
    await teams.verdict('s2', true, '');
    await teams.turnEnded('s2', 'done');
    assert.equal(teams.run(run.id)!.members[0].step, 'done');
  });

  it('does not repeat an update when the turn ends only to wait, and still posts the rest', async () => {
    const { teams, run, said } = await launched(release());
    const texts = () => teams.run(run.id)!.feed!.filter((post) => post.from === 'm1' && post.text).map((post) => post.text);
    await teams.userSays(run.id, 'go PR @Pia');
    await teams.say('s2', 'PR ouverte, je surveille la CI.', true);
    said.set('s2', 'La PR est ouverte et je surveille la CI.');
    await teams.turnEnded('s2', 'done');
    assert.deepEqual(texts(), ['PR ouverte, je surveille la CI.']);
    said.set('s2', 'La CI est rouge, je relance.');
    await teams.turnEnded('s2', 'done');
    assert.equal(texts().at(-1), 'La CI est rouge, je relance.', 'a turn without an update posts its words');
    await teams.say('s2', 'Je regarde les checks.', true);
    said.set('s2', 'Je relance la CI ou pas ?');
    await teams.turnEnded('s2', 'done');
    assert.equal(texts().at(-1), 'Je relance la CI ou pas ?', 'a question always goes out');
    await teams.say('s2', 'CI verte.', true);
    await teams.verdict('s2', true, '');
    said.set('s2', 'La PR est prête à relire.');
    await teams.turnEnded('s2', 'done');
    assert.equal(texts().at(-1), 'La PR est prête à relire.', 'the final report always goes out');
  });

  it('starts an agent after a delay once the others are done', async () => {
    let now = 1_000_000;
    const { teams, run, started } = await launched(input({ members: [member('m1', 'A'), member('m2', 'B', { after: ['m1'], wait: { kind: 'delay', minutes: 60 } })] }), {}, { now: () => now });
    await teams.turnEnded('s2', 'done');
    assert.equal(teams.run(run.id)!.members[1].step, 'ready');
    now += 59 * 60_000;
    sweep(teams);
    await settle();
    assert.ok(!started.some((each) => each.name === 'B'));
    now += 60_000;
    sweep(teams);
    await settle();
    assert.equal(started.at(-1)?.name, 'B');
  });

  it('does not start an agent waiting for the lead until the lead starts it', async () => {
    const { teams, run, started } = await launched(input({ members: [member('m1', 'A'), member('m2', 'B', { after: ['m1'], wait: { kind: 'lead' } })] }));
    await teams.turnEnded('s2', 'done');
    sweep(teams);
    await settle();
    assert.equal(teams.run(run.id)!.members[1].step, 'ready');
    assert.ok(await teams.startNow(run.id, 'm2'));
    assert.equal(started.at(-1)?.name, 'B');
  });

  it('sends a KO back along its KO output, then lets the work go on once it passes', async () => {
    const { teams, run, started, sent } = await launched(input({ members: [member('m1', 'Dev'), member('m2', 'QA', { after: ['m1'], afterKo: [] }), member('m3', 'Ship', { after: ['m2'] })].map((each) => (each.id === 'm1' ? { ...each, afterKo: ['m2'] } : each)) }));
    await teams.turnEnded('s2', 'done');
    assert.equal(started.at(-1)?.name, 'QA');
    await teams.verdict('s3', false, 'bouton cassé');
    await teams.turnEnded('s3', 'done');
    assert.equal(teams.run(run.id)!.halted, undefined);
    assert.equal(teams.run(run.id)!.members[0].step, 'started');
    assert.ok(sent.some((each) => each.sessionId === 's2' && each.text.includes('bouton cassé')));
    await teams.turnEnded('s2', 'done');
    assert.equal(teams.run(run.id)!.members[1].step, 'started');
    await teams.verdict('s3', true, '');
    await teams.turnEnded('s3', 'done');
    assert.equal(started.at(-1)?.name, 'Ship');
  });

  it('falls back to the KO policy when the agent on the KO output cannot take it back', async () => {
    const { teams, run } = await launched(input({ members: [member('m1', 'Dev', { afterKo: ['m2'] }), member('m2', 'QA', { after: ['m1'] })] }));
    await teams.turnEnded('s2', 'done');
    teams.run(run.id)!.members[0].sentBack = 10;
    await teams.verdict('s3', false, 'toujours cassé');
    await teams.turnEnded('s3', 'done');
    assert.equal(teams.run(run.id)!.halted, true);
    await new Promise((done) => setTimeout(done, 50));
  });

  it('ignores a closed pull request when it waits for all of them', async () => {
    const links = new Map<string, PullRequestLink[]>();
    const { teams, started } = await launched(release([{}, { wait: { kind: 'pullRequest', event: 'merged', from: 'm1', all: true } }]), {}, { pullRequests: (id) => links.get(id) ?? [] });
    links.set('s2', [link({ state: 'merged' }), link({ repo: 'acme/front', url: 'https://github.com/acme/front/pull/3', number: 3, state: 'closed' })]);
    await teams.verdict('s2', true, '');
    await teams.turnEnded('s2', 'done');
    sweep(teams);
    await settle();
    assert.equal(started.at(-1)?.name, 'Dan');
  });

  it('keeps a pull request wait on an agent before it', () => {
    const parsed = parseTeamInput(input({ members: [member('m1', 'A'), member('m2', 'B', { after: ['m1'], wait: { kind: 'pullRequest', event: 'merged', from: 'm3' } }), member('m3', 'C', { after: ['m2'] })] }));
    assert.ok('input' in parsed);
    assert.deepEqual(parsed.input.members[1].wait, { kind: 'pullRequest', event: 'merged', from: 'm1' });
  });

  it('starts an agent linked to a KO output only on a KO', async () => {
    const { teams, run, started } = await launched(input({ members: [member('m1', 'QA'), member('m2', 'Fix', { afterKo: ['m1'] })] }));
    assert.deepEqual(started.map((each) => each.name), ['Nora', 'QA']);
    await teams.verdict('s2', false, 'KO');
    await teams.turnEnded('s2', 'done');
    assert.equal(started.at(-1)?.name, 'Fix');
    assert.equal(teams.run(run.id)!.halted, undefined);
  });

  it('tells once about an agent past its limit, and stops the run when asked to', async () => {
    let now = 1_000_000;
    const late: string[] = [];
    const { teams, run } = await launched(input({ members: [member('m1', 'A', { limit: { minutes: 30, action: 'halt' } })] }), {}, { now: () => now, onLate: (_, name) => late.push(name) });
    now += 31 * 60_000;
    sweep(teams);
    sweep(teams);
    await settle();
    assert.deepEqual(late, ['A']);
    assert.equal(teams.run(run.id)!.halted, true);
    await new Promise((done) => setTimeout(done, 50));
  });

  it('reads the older afterYou as a wait for the user', () => {
    const parsed = parseTeamInput({ ...input(), members: [{ id: 'm1', name: 'A', after: [], afterYou: true, pause: 'go MEP' }] });
    assert.ok('input' in parsed);
    assert.deepEqual(parsed.input.members[0].wait, { kind: 'you', label: 'go MEP' });
  });
});

describe('teams talking after their part', () => {
  it('brings the answer of an agent that had finished back to the one who asked', async () => {
    const { teams, run, sent, said } = await launched(input({ members: [member('m1', 'Dev'), member('m2', 'QA', { after: ['m1'] })] }));
    said.set('s2', 'Done');
    await teams.turnEnded('s2', 'done');
    sent.length = 0;
    await teams.say('s1', '@Dev why not the homepage?');
    said.set('s2', '@Nora nothing reads its collection');
    await teams.turnEnded('s2', 'done');
    assert.ok(sent.some((each) => each.sessionId === 's1' && each.text.includes('nothing reads its collection')));
    assert.ok(teams.run(run.id)!.feed!.some((post) => post.kind === 'say' && post.from === 'm1' && post.text?.includes('nothing reads its collection')));
  });

  it('hands on the tags of an answer given after its part, to those that had finished too', async () => {
    const { teams, run, sent, said } = await launched(input({ members: [member('m1', 'Dev'), member('m2', 'Review', { after: ['m1'] }), member('m3', 'QA', { after: ['m2'] })] }));
    for (const id of ['s2', 's3', 's4']) { said.set(id, 'Done'); await teams.turnEnded(id, 'done'); }
    await teams.userSays(run.id, '@Dev closer to the mockup please');
    sent.length = 0;
    said.set('s2', 'Redone. @Review can you read it? @QA the pages still run');
    await teams.turnEnded('s2', 'done');
    assert.deepEqual(sent.map((each) => each.sessionId).sort(), ['s3', 's4']);
    assert.deepEqual(teams.run(run.id)!.feed!.at(-1)?.members, ['m2', 'm3']);
    said.set('s3', 'Fine by me.');
    await teams.turnEnded('s3', 'done');
    assert.equal(teams.run(run.id)!.feed!.at(-1)?.text, 'Fine by me.');
  });

  it('hands on the tags of an answer that ends its part, once each', async () => {
    const { teams, run, sent, said } = await launched(input({ members: [member('m1', 'Dev'), member('m2', 'Review', { after: ['m1'] }), member('m3', 'QA')] }));
    said.set('s3', 'Done');
    await teams.turnEnded('s3', 'done');
    await teams.userSays(run.id, '@Dev closer to the mockup please');
    sent.length = 0;
    said.set('s2', 'Redone. @QA have a look');
    await teams.turnEnded('s2', 'done');
    assert.equal(sent.filter((each) => each.sessionId === 's3').length, 1);
  });

  it('stops two agents that keep tagging each other in their answers', async () => {
    const { teams, run, sent, said } = await launched(input({ members: [member('m1', 'Dev'), member('m2', 'QA')] }));
    for (const id of ['s2', 's3']) { said.set(id, 'Done'); await teams.turnEnded(id, 'done'); }
    await teams.userSays(run.id, '@Dev thank QA');
    sent.length = 0;
    said.set('s2', 'Thanks @QA');
    said.set('s3', 'Thanks @Dev');
    for (let turn = 0; turn < MAX_CHATTER + 10; turn++) await teams.turnEnded(turn % 2 ? 's3' : 's2', 'done');
    assert.equal(sent.filter((each) => each.sessionId !== 's1').length, MAX_CHATTER);
    assert.equal(sent.filter((each) => each.sessionId === 's1').length, 1, 'the lead hears it once');
  });

  it('sends a KO that tags the agent taking it back only once, with its whole words', async () => {
    const { teams, sent, said } = await launched(input({ members: [member('m1', 'Dev', { afterKo: ['m2'] }), member('m2', 'QA', { after: ['m1'] })] }));
    await teams.turnEnded('s2', 'done');
    sent.length = 0;
    await teams.verdict('s3', false, 'jobs 500');
    said.set('s3', '@Dev the job page breaks on a draft without skills, line 87');
    await teams.turnEnded('s3', 'done');
    const toDev = sent.filter((each) => each.sessionId === 's2');
    assert.equal(toDev.length, 1);
    assert.match(toDev[0].text, /without skills, line 87/);
    assert.doesNotMatch(toDev[0].text, /@Dev/);
  });

  it('reaches an agent by its role when that role is its own', async () => {
    const { teams, sent } = await launched(input({ members: [member('m1', 'Dev', { job: 'Code' }), member('m2', 'Review', { job: 'Relecture' }), member('m3', 'QA', { job: 'Relecture' })] }));
    sent.length = 0;
    await teams.say('s1', '@Code look at it');
    assert.deepEqual(sent.map((each) => each.sessionId), ['s2']);
    assert.deepEqual(teams.lostTags(teams.allRuns()[0].id, '@Code @Relecture'), ['@Relecture']);
  });
});
