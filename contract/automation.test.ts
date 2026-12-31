// What runs on its own, as a page sees it: triggers (by hand, by webhook, by clock), their scripts, pipelines and the
// places all of them share.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { type TestContext, test } from 'node:test';
import { pathToFileURL } from 'node:url';
import { throwaway } from '../scripts/bench/throwaway.ts';
import type { OfficeEvent, ServerMessage } from '../shared/protocol.ts';
import { DEFAULT_LEAD, DEFAULT_TEAM, type TeamInput, type TeamMember, type TeamRun, type TeamsState } from '../shared/teams.ts';
import { DEFAULT_TRIGGER, NO_RESTRICT, type TriggerInput, type TriggerRun, type TriggersState } from '../shared/triggers.ts';
import { type Options, type Page, type Server, start, until } from './harness.ts';
import { WINDOWS } from './stand-in.ts';

const LIMIT = { timeout: 180_000 };
const KEY = 'made up/key+value=4242';
/** every way the key could be read back from a text */
const WRITINGS = [KEY, encodeURIComponent(KEY), Buffer.from(KEY).toString('base64').replaceAll('=', '')];

// The stand-in, noting what it was started with: a server hands each session the address of its own MCP tools there,
// which is how an agent of a pipeline gives its verdict.
const stand = throwaway();
const CLAUDE = path.join(stand.root, 'claude.mjs');
writeFileSync(CLAUDE, `#!/usr/bin/env node
import { appendFileSync } from 'node:fs';
appendFileSync(process.env.HOME + '/claude-args.jsonl', JSON.stringify(process.argv.slice(2)) + '\\n');
await import(${JSON.stringify(pathToFileURL(path.join(import.meta.dirname, 'fake-claude.ts')).href)});
`, { mode: 0o755 });

let scripts = 0;
/** The script `unix`. Windows runs a trigger's and a pipeline's script with cmd: there `js`, run by node, does the same. */
function shell(unix: string, js: string) {
  if (!WINDOWS) return unix;
  const file = path.join(stand.root, `script-${++scripts}.cjs`);
  writeFileSync(file, js);
  return `node "${file}"`;
}

async function office(t: TestContext, { env, ...options }: Options = {}) {
  const server = await start(t, { ...options, env: { CLAUDE_BIN: CLAUDE, ...env } });
  return { server, page: await server.connect() };
}

/** What `find` gives from the latest state of its kind the page was told, waited for. */
async function told<K extends 'teams' | 'triggers', R>(page: Page, t: K, what: string, find: (state: K extends 'teams' ? TeamsState : TriggersState) => R, seconds = 30) {
  let last: ServerMessage | undefined;
  return until(what, seconds, () => {
    last = page.messages.findLast((message) => message.t === t);
    return last && find((last as unknown as { state: Parameters<typeof find>[0] }).state);
  }).catch((error: Error) => { throw new Error(`${error.message}\nlast ${t}: ${JSON.stringify(last).slice(0, 4000)}`); });
}

/** The events of a session's thread. */
async function thread(page: Page, sessionId: string) {
  const from = page.send({ t: 'log', sessionId, after: 0 });
  return (await page.wait('log', { sessionId }, from)).events.map(({ ev }) => ev);
}

/** What a session was told, turn by turn, and what it answered. */
const textsOf = async (page: Page, sessionId: string, k: 'start' | 'say') => (await thread(page, sessionId)).flatMap((ev: OfficeEvent) => (ev.k === k ? [ev.text] : []));

// ── triggers ──

const triggerInput = (server: Server, over: Partial<TriggerInput>): TriggerInput => ({
  ...DEFAULT_TRIGGER, name: 'Chore', cwd: server.work, prompt: 'Tidy the notes.', kind: 'webhook', remote: false, ...over,
});

/** Saves a trigger and gives it as the page is told of it, with its id and token. */
async function saveTrigger(page: Page, server: Server, over: Partial<TriggerInput>) {
  const input = triggerInput(server, over);
  page.send({ t: 'saveTrigger', trigger: input });
  return told(page, 'triggers', `the trigger ${input.name}`, (state) => state.triggers.find((trigger) => trigger.name === input.name));
}

/** The firings of a trigger once `find` likes them. */
const runsOf = (page: Page, triggerId: string, what: string, find: (run: TriggerRun) => boolean, seconds?: number) =>
  told(page, 'triggers', what, (state) => state.runs.find((run) => run.triggerId === triggerId && find(run)), seconds);

const allRuns = (page: Page) => told(page, 'triggers', 'the firings', (state) => state.runs);

test('a trigger run by hand starts a session on its prompt, even turned off', LIMIT, async (t) => {
  const { server, page } = await office(t);
  const trigger = await saveTrigger(page, server, { enabled: false });
  page.send({ t: 'runTrigger', id: trigger.id });
  const run = await runsOf(page, trigger.id, 'the run to start', (each) => each.outcome === 'started');
  assert.equal(run.source, 'manual');
  const { session } = await page.wait('session', { session: { id: run.sessionId } });
  assert.deepEqual([session.trigger?.id, session.trigger?.name], [trigger.id, 'Chore']);
  await page.wait('ev', { sessionId: run.sessionId, ev: { k: 'end', ok: true } });
  const [first] = await textsOf(page, run.sessionId!, 'start');
  // the run is named to it first, then comes the prompt
  assert.match(first, /"Chore"[\s\S]*\n\nTidy the notes\.$/);
  assert.deepEqual(await textsOf(page, run.sessionId!, 'say'), [`new conversation, you said: ${first}`]);
});

test('a webhook with its token starts a run with the body as data, any other call starts nothing', LIMIT, async (t) => {
  const { server, page } = await office(t);
  const trigger = await saveTrigger(page, server, {});
  const off = await saveTrigger(page, server, { name: 'Off', enabled: false });
  const { hookBase, hooksPort } = await told(page, 'triggers', 'the addresses', (state) => state);
  assert.equal(hookBase, `http://127.0.0.1:${server.port}/hooks`);
  assert.equal(hooksPort, server.hooksPort);
  const call = async (url: string, init: RequestInit = {}) => {
    const answer = await fetch(url, { method: 'POST', body: '{"issue": 7}', signal: AbortSignal.timeout(30_000), ...init });
    return { status: answer.status, body: await answer.text() };
  };
  const url = `${hookBase}/${trigger.id}/${trigger.token}`;
  const wrong = trigger.token.slice(0, -1) + (trigger.token.endsWith('A') ? 'B' : 'A');
  const refused = { status: 404, body: '' };
  assert.deepEqual(await call(`${hookBase}/${trigger.id}/${wrong}`), refused, 'a wrong token');
  assert.deepEqual(await call(`${hookBase}/${trigger.id}/${off.token}`), refused, "another trigger's token");
  assert.deepEqual(await call(`${hookBase}/${off.id}/${off.token}`), refused, 'turned off');
  assert.deepEqual(await call(url, { method: 'GET', body: undefined }), refused, 'a GET');
  assert.deepEqual(await call(url, { headers: { origin: `http://127.0.0.1:${server.port}` } }), refused, 'from a browser');

  // on the port a tunnel points at
  const taken = await call(`http://127.0.0.1:${server.hooksPort}/hooks/${trigger.id}/${trigger.token}`);
  assert.deepEqual([taken.status, JSON.parse(taken.body)], [202, { outcome: 'started' }]);
  const run = await runsOf(page, trigger.id, 'the run to start', (each) => each.outcome === 'started');
  assert.equal(run.source, 'webhook');
  assert.equal((await allRuns(page)).length, 1, 'the refused calls left no run');
  await page.wait('ev', { sessionId: run.sessionId, ev: { k: 'end', ok: true } });
  const [first] = await textsOf(page, run.sessionId!, 'start');
  assert.match(first, /Tidy the notes\.\n\n[\s\S]*<(webhook-data-[0-9a-f]{12})>\n\{\n {2}"issue": 7\n\}\n<\/\1>$/);
});

test('a cron trigger runs by its clock, one turned off does not', LIMIT, async (t) => {
  const { server, page } = await office(t);
  const off = await saveTrigger(page, server, { name: 'Off', kind: 'cron', cron: '* * * * *', enabled: false });
  const trigger = await saveTrigger(page, server, { kind: 'cron', cron: '* * * * *' });
  const run = await runsOf(page, trigger.id, 'the clock to start it', (each) => each.outcome === 'started', 90);
  assert.equal(run.source, 'cron');
  await page.wait('ev', { sessionId: run.sessionId, ev: { k: 'end', ok: true } });
  assert.ok((await allRuns(page)).every((each) => each.triggerId !== off.id));
});

test('a script gets its keys and what it was sent, and what it prints is masked', LIMIT, async (t) => {
  const { server, page } = await office(t);
  const printing = shell('read -r sent; echo "length $(printf %s "$API_TOKEN" | wc -c | tr -d " "), sent $sent"; echo "$API_TOKEN"; printf %s "$API_TOKEN" | base64', `
    const sent = require('node:fs').readFileSync(0, 'utf8').split('\\n')[0], key = process.env.API_TOKEN;
    console.log('length ' + Buffer.byteLength(key) + ', sent ' + sent);
    console.log(key);
    console.log(Buffer.from(key).toString('base64'));`);
  const script = (command: string) => ({ command, minutes: 1, keys: ['API_TOKEN'], cwd: '', only: true as const });
  const good = await saveTrigger(page, server, { name: 'Prints', script: script(printing) });
  const bad = await saveTrigger(page, server, { name: 'Fails', script: script(shell('echo "no luck with $API_TOKEN"; exit 3', "console.log('no luck with ' + process.env.API_TOKEN); process.exit(3)")) });
  for (const { id } of [good, bad]) page.send({ t: 'triggerKeys', id, entries: [{ name: 'API_TOKEN', value: KEY }] });
  await told(page, 'triggers', 'both keys to be kept', (state) => state.keys[good.id]?.includes('API_TOKEN') && state.keys[bad.id]?.includes('API_TOKEN'));

  page.send({ t: 'runTrigger', id: good.id, body: 'hello\n' });
  const ran = await runsOf(page, good.id, 'the script to end', (run) => run.outcome === 'started');
  assert.deepEqual([ran.end, ran.script?.code, ran.sessionId], ['succeeded', 0, undefined]);
  // what may be left of a masked base64 is its padding
  assert.match(ran.script!.output.trim(), new RegExp(`^length ${KEY.length}, sent hello\\n•••\\n•••={0,2}$`));
  page.send({ t: 'runTrigger', id: bad.id });
  const failed = await runsOf(page, bad.id, 'the script to fail', (run) => run.end === 'errored');
  assert.equal(failed.script?.code, 3);
  assert.match(failed.error!, /no luck with •••/);

  const everything = JSON.stringify(page.messages) + readFileSync(path.join(server.office, 'triggers.json'), 'utf8');
  for (const writing of WRITINGS) assert.ok(!everything.includes(writing), `the key as ${writing}`);
});

test('a condition script decides whether the run starts, and hands on what it wrote', LIMIT, async (t) => {
  const { server, page } = await office(t);
  const condition = async (name: string, command: string) => {
    const trigger = await saveTrigger(page, server, { name, script: { command, minutes: 1, keys: [], cwd: '', give: true } });
    page.send({ t: 'runTrigger', id: trigger.id });
    return runsOf(page, trigger.id, `${name} to be decided`, (run) => run.outcome !== 'script');
  };
  const nothing = await condition('Nothing', shell('exit 118', 'process.exit(118)'));
  assert.deepEqual([nothing.outcome, nothing.sessionId], ['skipped', undefined]);
  const broken = await condition('Broken', shell('echo oops; exit 1', "console.log('oops'); process.exit(1)"));
  assert.deepEqual([broken.outcome, broken.sessionId], ['failed', undefined]);
  assert.match(broken.error!, /oops/);
  const go = await condition('Go', shell('echo two new issues', "console.log('two new issues')"));
  assert.equal(go.outcome, 'started');
  await page.wait('ev', { sessionId: go.sessionId, ev: { k: 'end', ok: true } });
  const [first] = await textsOf(page, go.sessionId!, 'start');
  assert.match(first, /Tidy the notes\.\n\n[\s\S]*<(script-output-[0-9a-f]{12})>\ntwo new issues\n\n?<\/\1>$/);
});

// ── pipelines ──

const member = (id: string, name: string, after: string[], more: Partial<TeamMember> = {}): TeamMember => ({
  id, name, job: '', command: '', prompt: '', model: '', effort: '', after, ...more,
});
const scriptStep = (command: string, after: string[], more: Partial<TeamMember> = {}) =>
  member('check', 'Check', after, { script: { command, minutes: 1, keys: [] }, ...more });

/** Saves a pipeline led by Paula and launches it. */
async function launch(page: Page, server: Server, members: TeamMember[]) {
  const team: TeamInput = { ...DEFAULT_TEAM, name: 'Build', cwd: server.work, lead: { ...DEFAULT_LEAD, name: 'Paula' }, members };
  page.send({ t: 'saveTeam', team });
  const saved = await told(page, 'teams', 'the pipeline', (state) => state.teams[0]);
  page.send({ t: 'launchTeam', id: saved.id, task: 'Ship the thing.' });
  return (await told(page, 'teams', 'its run', (state) => state.runs[0])).id;
}

/** The run once `find` likes it. */
const runWhere = (page: Page, runId: string, what: string, find: (run: TeamRun) => unknown) =>
  told(page, 'teams', what, (state) => state.runs.find((run) => run.id === runId && find(run)));

const memberOf = (run: TeamRun, id: string) => run.members.find((each) => each.memberId === id)!;
const stepsOf = (run: TeamRun) => run.members.map((each) => [each.memberId, each.step, each.verdict].filter(Boolean).join(' '));
const at = (page: Page, runId: string, id: string, step: string) => runWhere(page, runId, `${id} ${step}`, (run) => memberOf(run, id).step === step);
const feedOf = (run: TeamRun) => (run.feed ?? []).map((post) => [post.kind, post.from, post.members?.join()].filter(Boolean).join(' '));

/** A turn of a pipeline's agent kept open on a card, during which it calls one of its own MCP tools: what it is told. */
async function calls(server: Server, page: Page, sessionId: string, name: string, given: object) {
  const from = page.send({ t: 'send', sessionId, text: 'ask permission' });
  const { ev } = await page.wait('ev', { sessionId, ev: { k: 'ask' } }, from) as { ev: Extract<OfficeEvent, { k: 'ask' }> };
  const started = readFileSync(path.join(server.home, 'claude-args.jsonl'), 'utf8').trim().split('\n').map((line) => JSON.parse(line) as string[]);
  const args = started.findLast((each) => each.includes(sessionId) && each.includes('--mcp-config'))!;
  const configs = args.slice(args.indexOf('--mcp-config') + 1).filter((each) => each.startsWith('{'));
  const url = configs.map((each) => (JSON.parse(each) as { mcpServers?: Record<string, { url?: string }> }).mcpServers?.['open-space']?.url).find(Boolean)!;
  const answer = await fetch(url, {
    method: 'POST', headers: { 'content-type': 'application/json', accept: 'application/json, text/event-stream' }, signal: AbortSignal.timeout(30_000),
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: given } }),
  });
  const { result } = await answer.json() as { result: { isError?: boolean; content: { text: string }[] } };
  page.send({ t: 'answer', sessionId, requestId: ev.requestId, decision: 'allow' });
  return { refused: result.isError ?? false, said: result.content[0]?.text ?? '' };
}

async function verdict(server: Server, page: Page, sessionId: string, ok: boolean, reason: string, agents: string[] = []) {
  const { refused, said } = await calls(server, page, sessionId, 'pipeline_verdict', { ok, reason, agents });
  assert.equal(refused, false, said);
}

test('a pipeline: a script and an agent send work back, verdicts and the go of the user let it on', LIMIT, async (t) => {
  const { server, page } = await office(t);
  // Fails the first time it runs, passes from then on. It takes a second, as a real check does: one that fails at once
  // can send the work back before the step it checked is closed, and is then taken for the one it was waiting for.
  const command = shell('sleep 1; echo run >> checks; test "$(grep -c run checks)" -gt 1 || { echo "no tests yet"; exit 1; }', `
    const fs = require('node:fs');
    setTimeout(() => {
      fs.appendFileSync('checks', 'run\\n');
      if (fs.readFileSync('checks', 'utf8').split('run').length < 3) { console.log('no tests yet'); process.exitCode = 1; }
    }, 1000);`);
  const runId = await launch(page, server, [
    member('ada', 'Ada', [], { afterKo: ['check', 'quinn'] }),
    scriptStep(command, ['ada']),
    member('quinn', 'Quinn', ['check'], { finish: 'verdict' }),
    member('rita', 'Rita', ['quinn'], { wait: { kind: 'you' } }),
  ]);

  // the script's KO goes back to Ada, and the script runs again on her work
  const tried = await runWhere(page, runId, 'Quinn to start', (run) => memberOf(run, 'quinn').step === 'started' && memberOf(run, 'quinn').sessionId);
  assert.deepEqual([memberOf(tried, 'ada').sentBack, memberOf(tried, 'check').verdict], [1, 'ok']);
  const ada = memberOf(tried, 'ada').sessionId!;
  const [, redo] = await textsOf(page, ada, 'start');
  assert.match(redo, /Check[\s\S]*no tests yet/);
  assert.ok(feedOf(tried).includes('ko check') && feedOf(tried).includes('sentBack check ada'), feedOf(tried).join(', '));

  // an agent that ends a turn without a verdict is not done
  const quinn = memberOf(tried, 'quinn').sessionId!;
  const unsaid = await runWhere(page, runId, 'its turn to end without one', (run) => memberOf(run, 'quinn').nudged);
  assert.deepEqual(stepsOf(unsaid), ['ada done', 'check done ok', 'quinn started', 'rita waiting']);

  // its KO goes back to Ada too, the script runs again, and Quinn gets the work back
  await verdict(server, page, quinn, false, 'the button does nothing');
  const back = await runWhere(page, runId, 'the work to come back to Quinn', (run) => feedOf(run).includes('returned ada quinn') && memberOf(run, 'quinn').step === 'started' && !memberOf(run, 'quinn').verdict);
  assert.equal(memberOf(back, 'ada').sentBack, 2);
  assert.equal(readFileSync(path.join(server.work, 'checks'), 'utf8'), 'run\nrun\nrun\n');
  assert.match((await textsOf(page, ada, 'start'))[2], /the button does nothing/);
  await until('Quinn to be given the work', 30, async () => (await textsOf(page, quinn, 'start')).some((text) => text.includes('Ada')));

  await verdict(server, page, quinn, true, 'works');
  const ready = await at(page, runId, 'rita', 'ready');
  assert.deepEqual(stepsOf(ready), ['ada done', 'check done ok', 'quinn done ok', 'rita ready']);
  assert.ok(!memberOf(ready, 'rita').sessionId, 'nothing starts before the go');

  page.send({ t: 'approveTeamMember', runId, memberId: 'rita' });
  // the room says it once everybody is done: the one "done" that names no one
  const done = await runWhere(page, runId, 'all to be done', (run) => feedOf(run).includes('done') && memberOf(run, 'rita').step === 'done');
  assert.ok(!done.halted);
});

test('an agent recruits others for the run alone, and what follows waits for all of them', LIMIT, async (t) => {
  const { server, page } = await office(t);
  const runId = await launch(page, server, [
    member('scout', 'Scout', [], { finish: 'verdict', recruit: { max: 3, models: ['sonnet', 'opus'], agent: 'developer' } }),
    member('quinn', 'Quinn', ['scout'], { finish: 'verdict' }),
  ]);
  const started = await runWhere(page, runId, 'Scout to look around', (run) => memberOf(run, 'scout').nudged);
  const scout = memberOf(started, 'scout').sessionId!;
  assert.match((await textsOf(page, scout, 'start'))[0], /pipeline_recruit/);
  const lots = [{ name: 'Web', task: 'Fix the page.', folders: ['web'], model: 'opus' }, { name: 'Api', task: 'Fix the routes.', folders: ['api'], model: 'sonnet' }];
  const shared = await calls(server, page, scout, 'pipeline_recruit', { lots: [lots[0], { ...lots[1], folders: ['web/api'] }] });
  assert.ok(shared.refused && shared.said.includes('Web') && shared.said.includes('Api'), shared.said);
  const taken = await calls(server, page, scout, 'pipeline_recruit', { lots });
  assert.equal(taken.refused, false, taken.said);
  assert.equal((await calls(server, page, scout, 'pipeline_recruit', { lots })).refused, true, 'once per run');
  const there = await runWhere(page, runId, 'them to be there', (run) => run.members.length === 4);
  const [, web, api] = there.members.map((each) => each.memberId);
  assert.deepEqual(there.crew?.members.map((each) => [each.name, each.model, each.after.length, each.recruitedBy]), [['Scout', '', 0, undefined], ['Web', 'opus', 1, 'scout'], ['Api', 'sonnet', 1, 'scout'], ['Quinn', '', 2, undefined]]);
  assert.deepEqual(there.feed?.findLast((post) => post.kind === 'recruited')?.members, [web, api]);
  assert.deepEqual((await told(page, 'teams', 'the saved pipeline', (state) => state.teams[0])).members.map((each) => each.name), ['Scout', 'Quinn']);

  await verdict(server, page, scout, true, 'split');
  const judged = await runWhere(page, runId, 'Quinn to start after both', (run) => memberOf(run, 'quinn').nudged);
  assert.deepEqual([memberOf(judged, web).step, memberOf(judged, api).step], ['done', 'done']);
  const modelOf = async (id: string) => (await page.wait('session', { session: { id: memberOf(judged, id).sessionId } })).session.model;
  assert.deepEqual([await modelOf(web), await modelOf(api)], ['opus', 'sonnet'], 'each on the model of its lot');
  const quinn = memberOf(judged, 'quinn').sessionId!;
  assert.match((await textsOf(page, memberOf(judged, api).sessionId!, 'start'))[0], /Fix the routes\./);
  assert.equal((await calls(server, page, quinn, 'pipeline_verdict', { ok: false, reason: 'broken' })).refused, true, 'a KO says whose');
  await verdict(server, page, quinn, false, 'the routes are open', ['Api']);
  const again = await runWhere(page, runId, 'the work to come back to Quinn', (run) => feedOf(run).includes(`returned ${api} quinn`) && memberOf(run, 'quinn').step === 'started' && !memberOf(run, 'quinn').verdict);
  assert.deepEqual([memberOf(again, web).sentBack, memberOf(again, api).sentBack, memberOf(again, 'quinn').kos], [undefined, 1, 1]);
});

test('a halted pipeline starts nothing until it is continued, and a KO with nobody to take it halts it', LIMIT, async (t) => {
  const { server, page } = await office(t);
  const step = scriptStep(shell('echo "token $API_TOKEN"; exit 2', "console.log('token ' + process.env.API_TOKEN); process.exit(2)"), ['ada']);
  step.script!.keys = ['API_TOKEN'];
  const runId = await launch(page, server, [member('ada', 'Ada', [], { prompt: 'keep writing' }), step, member('rita', 'Rita', ['check'])]);
  const writing = await runWhere(page, runId, 'Ada to start', (run) => memberOf(run, 'ada').sessionId);
  const ada = memberOf(writing, 'ada').sessionId!;
  await page.wait('partial', { sessionId: ada });
  page.send({ t: 'teamSecrets', runId, entries: [{ name: 'API_TOKEN', value: KEY }] });

  page.send({ t: 'haltTeamRun', runId });
  const halted = await at(page, runId, 'ada', 'interrupted');
  assert.equal(halted.halted, true);
  assert.equal(halted.feed?.at(-1)?.kind, 'halted');
  assert.deepEqual(stepsOf(halted), ['ada interrupted', 'check waiting', 'rita waiting']);
  await page.wait('ev', { sessionId: ada, ev: { k: 'end', ok: false, stopped: true } });

  page.send({ t: 'continueTeamRun', runId });
  // the script's KO stops it again, by itself this time
  const stopped = await runWhere(page, runId, 'the KO to halt it', (run) => run.halted && memberOf(run, 'check').step === 'done');
  assert.deepEqual(stepsOf(stopped), ['ada done', 'check done ko', 'rita waiting']);
  assert.equal(memberOf(stopped, 'check').script?.code, 2);
  assert.equal(memberOf(stopped, 'check').script?.output.trim(), 'token •••');
  const everything = JSON.stringify(page.messages) + readFileSync(path.join(server.office, 'teams.json'), 'utf8');
  for (const writingOfKey of WRITINGS) assert.ok(!everything.includes(writingOfKey), `the key as ${writingOfKey}`);
});

test('a restarted server has the pipeline as it was, its cut agent is launched again and the run goes on', LIMIT, async (t) => {
  const { server, page } = await office(t);
  await page.wait('preferences', {}, page.send({ t: 'preferences', preferences: { resumeWork: false } }));
  const runId = await launch(page, server, [
    member('ada', 'Ada', [], { prompt: 'keep writing' }),
    scriptStep(shell('echo all green', "console.log('all green')"), ['ada']),
    member('rita', 'Rita', ['check'], { wait: { kind: 'you' } }),
  ]);
  const writing = await runWhere(page, runId, 'Ada to start', (run) => memberOf(run, 'ada').sessionId);
  const ada = memberOf(writing, 'ada').sessionId!;
  await page.wait('partial', { sessionId: ada });
  // the run and the sessions are written a moment after they change: killed before that, there would be nothing to resume
  const saved = (name: string) => (existsSync(path.join(server.office, name)) ? readFileSync(path.join(server.office, name), 'utf8') : '');
  const working = () => saved('sessions.json') && (JSON.parse(saved('sessions.json')) as { sessions: { id: string; state: string }[] }).sessions.some((each) => each.id === ada && each.state === 'work');
  await until('the run and its agent to be saved', 10, () => saved('teams.json').includes(ada) && working());
  await server.restart('SIGKILL');

  const second = await server.connect();
  const cut = await at(second, runId, 'ada', 'interrupted');
  assert.deepEqual(stepsOf(cut), ['ada interrupted', 'check waiting', 'rita waiting']);
  assert.equal(cut.feed?.at(-1)?.kind, 'interrupted');
  second.send({ t: 'relaunchTeamMember', runId, memberId: 'ada' });
  const ready = await at(second, runId, 'rita', 'ready');
  assert.equal(memberOf(ready, 'ada').sessionId, ada, 'the same conversation goes on');
  assert.match((await textsOf(second, ada, 'say')).at(-1)!, /^resumed conversation/);
  assert.deepEqual(stepsOf(ready), ['ada done', 'check done ok', 'rita ready']);
  assert.equal(memberOf(ready, 'check').script?.output.trim(), 'all green');

  // waiting for the user's go, nothing is lost either
  await until('the wait to be saved', 10, () => saved('teams.json').includes('"ready"'));
  await server.restart();
  const third = await server.connect();
  assert.deepEqual(stepsOf(await at(third, runId, 'rita', 'ready')), ['ada done', 'check done ok', 'rita ready']);
  third.send({ t: 'approveTeamMember', runId, memberId: 'rita' });
  await at(third, runId, 'rita', 'done');
});

test('a pipeline cut by a crash goes on by itself', LIMIT, async (t) => {
  const { server, page } = await office(t);
  const runId = await launch(page, server, [member('ada', 'Ada', [], { prompt: 'keep writing' }), member('rita', 'Rita', ['ada'], { wait: { kind: 'you' } })]);
  const ada = await runWhere(page, runId, 'Ada to start', (run) => memberOf(run, 'ada').sessionId).then((run) => memberOf(run, 'ada').sessionId!);
  await page.wait('partial', { sessionId: ada });
  const saved = (name: string) => (existsSync(path.join(server.office, name)) ? readFileSync(path.join(server.office, name), 'utf8') : '');
  await until('the run and its agent to be saved', 10, () => saved('teams.json').includes(ada) && saved('sessions.json').includes('"state":"work"'));
  await server.restart('SIGKILL');
  const second = await server.connect();
  const ready = await at(second, runId, 'rita', 'ready');
  assert.deepEqual([memberOf(ready, 'ada').sessionId, ...stepsOf(ready)], [ada, 'ada done', 'rita ready']);
});

// ── where runs work ──

test('runs that go on in the same session keep its conversation, those on a worktree give it back empty', LIMIT, async (t) => {
  const { server, page } = await office(t);
  const git = (...args: string[]) => execFileSync('git', ['-c', 'user.name=Dev', '-c', 'user.email=dev@example.com', ...args], { cwd: server.work, encoding: 'utf8' }).trim();
  git('init', '-q', '-b', 'main');
  git('commit', '-q', '--allow-empty', '-m', 'first');

  const same = await saveTrigger(page, server, { name: 'Diary', kind: 'cron', cron: '0 0 1 1 *', runIn: 'same' });
  const fire = async (id: string) => {
    const before = await told(page, 'triggers', 'the runs', (state) => state.runs.filter((run) => run.triggerId === id).map((run) => run.id));
    page.send({ t: 'runTrigger', id });
    return runsOf(page, id, 'a new run', (run) => !before.includes(run.id) && run.outcome === 'started');
  };
  const first = await fire(same.id);
  await page.wait('ev', { sessionId: first.sessionId, ev: { k: 'end', ok: true } });
  const from = page.messages.length;
  const second = await fire(same.id);
  assert.equal(second.sessionId, first.sessionId);
  await page.wait('ev', { sessionId: first.sessionId, ev: { k: 'end', ok: true } }, from);
  assert.equal((await textsOf(page, first.sessionId!, 'start')).length, 2);
  page.send({ t: 'triggerKeys', id: same.id, entries: [{ name: 'API_KEY', value: KEY }] });
  await told(page, 'triggers', 'the key', (state) => state.keys[same.id]?.includes('API_KEY'));
  const keyed = await fire(same.id);
  await page.wait('session', { session: { id: keyed.sessionId, secrets: ['API_KEY'] } });
  const later = page.send({ t: 'forgetTriggerKey', id: same.id, name: 'API_KEY' });
  await until('the run to end', 30, () => page.messages.slice(from).filter((message) => message.t === 'ev' && message.sessionId === first.sessionId && message.ev.k === 'end').length >= 2);
  assert.equal((await fire(same.id)).sessionId, first.sessionId);
  await page.wait('session', { session: { id: keyed.sessionId, secrets: undefined } }, later);

  const apart = await saveTrigger(page, server, { name: 'Apart', kind: 'cron', cron: '0 0 1 1 *', runIn: 'worktree' });
  const run = await fire(apart.id);
  const { session } = await page.wait('session', { session: { id: run.sessionId, worktree: { base: 'main' } } });
  assert.notEqual(session.cwd, server.work);
  assert.equal(git('rev-parse', '--abbrev-ref', 'HEAD'), 'main');
});

// ── places ──

test('runs and pipelines wait for a place when all are taken, the user keeps theirs', LIMIT, async (t) => {
  // three places: two are kept for the user, one is left for what runs on its own
  const { server, page } = await office(t, { env: { OFFICE_MAX_LIVE: '3' } });
  const trigger = await saveTrigger(page, server, { prompt: 'keep writing', atOnce: 3 });
  const url = `http://127.0.0.1:${server.port}/hooks/${trigger.id}/${trigger.token}`;
  const call = () => fetch(url, { method: 'POST', signal: AbortSignal.timeout(90_000) }).then(async (answer) => [answer.status, await answer.json()]);
  assert.deepEqual(await call(), [202, { outcome: 'started' }]);
  const first = await runsOf(page, trigger.id, 'the first to start', (run) => run.outcome === 'started');
  await page.wait('partial', { sessionId: first.sessionId });

  assert.deepEqual(await call(), [202, { outcome: 'seat' }]);
  const waiting = await runsOf(page, trigger.id, 'the second to wait', (run) => run.outcome === 'seat');
  assert.deepEqual([waiting.places, waiting.sessionId], [1, undefined]);
  const places = await page.wait('places', { max: 3, shared: 1, locked: true, waiting: [{ title: 'Chore' }] });
  assert.equal(places.live, 1);

  const runId = await launch(page, server, [member('ada', 'Ada', [])]);
  const held = await runWhere(page, runId, 'its lead to wait', (run) => feedOf(run).includes('seat lead'));
  assert.equal(held.leadSessionId, undefined);

  // the user's own session still takes a place at once
  const from = page.send({ t: 'create', options: { cwd: server.work, name: 'Mine' } });
  const { session } = await page.wait('session', { session: { name: 'Mine' } }, from);
  page.send({ t: 'send', sessionId: session.id, text: 'hello' });
  await page.wait('ev', { sessionId: session.id, ev: { k: 'end', ok: true } }, from);

  page.send({ t: 'close', sessionId: first.sessionId! });
  const started = await runsOf(page, trigger.id, 'the second to start', (run) => run.id === waiting.id && run.outcome === 'started');
  await page.wait('partial', { sessionId: started.sessionId });
  // its turn over, it lets its place to the oldest waiting
  page.send({ t: 'interrupt', sessionId: started.sessionId! });
  await runWhere(page, runId, 'the lead to start', (run) => run.leadSessionId);
  await at(page, runId, 'ada', 'done');
});

test('a webhook may name the account of an agent by its email', LIMIT, async (t) => {
  const { server, page } = await office(t);
  await page.wait('accounts', { accounts: { 0: { email: 'dev@example.com' } } });
  const team: TeamInput = { ...DEFAULT_TEAM, name: 'Build', cwd: server.work, lead: { ...DEFAULT_LEAD, name: 'Paula' }, members: [member('ada', 'Ada', [])] };
  page.send({ t: 'saveTeam', team });
  const saved = await told(page, 'teams', 'the pipeline', (state) => state.teams[0]);
  const trigger = await saveTrigger(page, server, { team: saved.id, launchChoices: true });
  const call = async (account: string) => {
    const body = JSON.stringify({ members: [{ name: 'Ada', account }] });
    const answer = await fetch(`http://127.0.0.1:${server.hooksPort}/hooks/${trigger.id}/${trigger.token}`, { method: 'POST', body, signal: AbortSignal.timeout(30_000) });
    return [answer.status, await answer.text()];
  };
  const [refused, why] = await call('nobody@example.com');
  assert.equal(refused, 400, String(why));
  const [taken, said] = await call('DEV@example.com');
  assert.equal(taken, 202, String(said));
});

test('a pipeline put back on the default account stays there after a restart, one told nothing keeps its account', LIMIT, async (t) => {
  const { server, page } = await office(t);
  const input: TeamInput = { ...DEFAULT_TEAM, name: 'Build', cwd: server.work, lead: { ...DEFAULT_LEAD, name: 'Paula' }, members: [member('ada', 'Ada', [])] };
  const savedAs = (on: Page, note: string) => told(on, 'teams', `the pipeline ${note}`, (state) => state.teams.find((team) => team.note === note));
  page.send({ t: 'saveTeam', team: { ...input, note: 'made', account: 'main' } });
  const { id } = await savedAs(page, 'made');
  // an older page says nothing of the account
  page.send({ t: 'saveTeam', id, team: { ...input, note: 'untold' } });
  assert.equal((await savedAs(page, 'untold')).account, 'main');
  page.send({ t: 'saveTeam', id, team: { ...input, note: 'default', account: '' } });
  assert.equal((await savedAs(page, 'default')).account, undefined);

  await server.restart();
  assert.equal((await savedAs(await server.connect(), 'default')).account, undefined);
});

test('a run is filed in the sections of the list as a whole, by hand too, until it is forgotten', LIMIT, async (t) => {
  const { server, page } = await office(t);
  const runId = await launch(page, server, [member('ada', 'Ada', [])]);
  const run = await runWhere(page, runId, 'Ada to start', (each) => memberOf(each, 'ada').sessionId);
  const ada = memberOf(run, 'ada').sessionId!;
  const sections = [{ id: 'work', name: 'Work' }];
  const file = async (on: Page, placed: Record<string, string>) => {
    const from = on.send({ t: 'preferences', preferences: { listSections: { sections, placed } } });
    await on.wait('preferences', { preferences: { listSections: { placed } } }, from);
  };
  await file(page, { [`run:${runId}`]: 'work' });
  await runWhere(page, runId, 'it to be kept as filed by hand', (each) => each.manual?.section);

  // one of its sessions placed on its own: the next start gives the place to the run
  await file(page, { [ada]: 'work' });
  await page.wait('ev', { sessionId: ada, ev: { k: 'end', ok: true } });
  await server.restart();
  const again = await server.connect();
  const hello = await again.wait('hello');
  assert.deepEqual(hello.preferences.listSections?.placed, { [`run:${runId}`]: 'work' });

  again.send({ t: 'haltTeamRun', runId });
  const from = again.send({ t: 'forgetTeamRun', runId });
  await again.wait('preferences', { preferences: { listSections: { placed: {} } } }, from);
});

test('a pipeline: its lead and its agents start without the built-in tools they exclude', LIMIT, async (t) => {
  const { server, page } = await office(t);
  const restrict = { ...NO_RESTRICT, tools: ['Workflow'] };
  const lead = { ...DEFAULT_LEAD, name: 'Paula', restrict };
  page.send({ t: 'saveTeam', team: { ...DEFAULT_TEAM, name: 'Build', cwd: server.work, lead, members: [member('ada', 'Ada', [], { restrict })] } });
  const saved = await told(page, 'teams', 'the pipeline', (state) => state.teams[0]);
  assert.deepEqual(saved.lead.restrict, restrict);
  page.send({ t: 'launchTeam', id: saved.id, task: 'Ship the thing.' });
  const run = (await told(page, 'teams', 'its run', (state) => state.runs[0])).id;
  const started = await runWhere(page, run, 'both started', (each) => each.leadSessionId && memberOf(each, 'ada').sessionId);
  for (const sessionId of [started.leadSessionId!, memberOf(started, 'ada').sessionId!]) {
    // its first answer comes from a process that noted its start; writing to it would race with the run closing Ada
    await page.wait('ev', { sessionId, ev: { k: 'say' } });
    const lines = readFileSync(path.join(server.home, 'claude-args.jsonl'), 'utf8').trim().split('\n').map((line) => JSON.parse(line) as string[]);
    const args = lines.findLast((each) => each.includes(sessionId) && each.includes('--mcp-config'))!;
    assert.ok(args[args.indexOf('--disallowedTools') + 1].split(',').includes('Workflow'), `no Workflow denied: ${args.join(' ')}`);
  }
});
