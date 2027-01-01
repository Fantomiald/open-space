import type { SessionInfo } from '../../shared/protocol.ts';
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { agentCopy, DEFAULT_TEAM, LEAD, nextSteps, parseTeamInput, type TeamInput, type TeamMember, type TeamRun } from '../../shared/teams.ts';
import { addressedParts, handedIn, roomPages, FLOW_START, flowSpots, lastSentence, NODE_SIZE, runViewport, spotsBounds, uprightSpots, linkAfter, memberSpan, notHidden, outsideEndedRuns, placeMember, koTakenBy, runProgress, runState, withAgent, addAfter, addBeside, insertBetween, withWait, newWait, linkKo, unlinkKo, withoutMember, newScriptStep, postOutcome, scriptEnd, scriptRuns, linkRefusal, moveKo, runUprightSpots, withRecruit, withRecruitGroups, withRecruitPlaces } from './teams.ts';
import { blankAgent, copyOfAgent, freeAgentName } from './agents.ts';
import { AGENT_ID } from '../../shared/agents.ts';

const member = (id: string, after: string[] = []): TeamMember => ({ id, name: id, job: '', command: '', prompt: '', model: '', effort: '', after });
const team = (members: TeamMember[]): TeamInput => ({ ...DEFAULT_TEAM, name: 'T', cwd: '/tmp', lead: { ...DEFAULT_TEAM.lead, name: 'Bob' }, members });

test('flowSpots puts each agent one column after those it waits for', () => {
  const spots = flowSpots(team([member('a'), member('b', ['a']), member('c', ['a', 'b'])]));
  assert.ok(spots.get('a')!.x < spots.get('b')!.x);
  assert.ok(spots.get('b')!.x < spots.get('c')!.x);
  assert.ok(spots.get(FLOW_START)!.x < spots.get('a')!.x);
  assert.ok(spots.get(LEAD)!.y < spots.get('a')!.y);
});

test('flowSpots keeps a saved spot', () => {
  const moved = placeMember(team([member('a')]), 'a', { x: 900, y: 40 });
  assert.deepEqual(flowSpots(moved).get('a'), { x: 900, y: 40 });
});

test('linkAfter adds a wait, refuses loops, and the start link clears waits', () => {
  const base = team([member('a'), member('b', ['a'])]);
  assert.equal(linkAfter(base, 'b', 'a'), null);
  assert.equal(linkAfter(base, 'a', 'b'), null);
  assert.equal(linkAfter(base, 'a', 'a'), null);
  const third = linkAfter(team([member('a'), member('b'), member('c')]), 'a', 'c')!;
  assert.deepEqual(third.members[2].after, ['a']);
  assert.deepEqual(linkAfter(base, FLOW_START, 'b')!.members[1].after, []);
});

test('a saved spot survives the parse, a broken one is dropped', () => {
  const raw = { ...team([{ ...member('a'), spot: { x: 12.4, y: -3 } }, { ...member('b'), spot: { x: 'no' } as never }]), lead: { name: 'Bob', spot: { x: 1, y: 2 } } };
  const parsed = parseTeamInput(raw);
  assert.ok('input' in parsed);
  assert.deepEqual(parsed.input.members[0].spot, { x: 12, y: -3 });
  assert.equal(parsed.input.members[1].spot, undefined);
  assert.deepEqual(parsed.input.lead.spot, { x: 1, y: 2 });
});

test('an agent of the library joins a mission under its name, numbered when it is there already', () => {
  const once = withAgent(team([]), { id: 'designer', name: 'Lulu' });
  const twice = withAgent(once.team, { id: 'designer', name: 'Lulu' });
  assert.deepEqual(twice.team.members.map((each) => [each.name, each.agent]), [['Lulu', 'designer'], ['Lulu 2', 'designer']]);
  assert.equal(twice.id, twice.team.members[1].id);
});

test('a new agent gets an id the server takes, a copy a free name', () => {
  const made = blankAgent('Zed');
  assert.match(made.id, AGENT_ID);
  const library = [{ ...made, preset: true, modified: false }];
  const copy = copyOfAgent(library[0], library);
  assert.equal(copy.name, 'Zed 2');
  assert.notEqual(copy.id, made.id);
  assert.ok(!('preset' in copy));
  assert.equal(freeAgentName([{ name: 'Zed' }, { name: 'zed 2' }], 'Zed'), 'Zed 3');
});

test('counts the copies of an agent in a mission', () => {
  const members = [{ name: 'Pico', agent: 'dev' }, { name: 'Rex', agent: 'rev' }, { name: 'Pico 2', agent: 'dev' }];
  assert.deepEqual(members.map((each) => agentCopy(members, each.name)), [0, 0, 1]);
});

test('a run with an interrupted agent waits for the user', () => {
  const run = { id: 'r', teamId: 't', teamName: 'T', at: 0, task: '', members: [{ memberId: 'm1', step: 'interrupted' as const }] };
  assert.equal(runState(run, {}, {}), 'asking');
});

test('a run stopped on a failed agent is failed, not resting', () => {
  const run = { id: 'r', teamId: 't', teamName: 'T', at: 0, task: '', members: [{ memberId: 'm1', step: 'failed' as const }, { memberId: 'm2', step: 'waiting' as const }] };
  assert.equal(runState(run, {}, {}), 'failed');
});

test('a run with a failed agent and another waiting for a go waits for the user', () => {
  const run = { id: 'r', teamId: 't', teamName: 'T', at: 0, task: '', members: [{ memberId: 'm1', step: 'failed' as const }, { memberId: 'm2', step: 'ready' as const }] };
  assert.equal(runState(run, {}, {}), 'asking');
});

test('the sessions of a closed run leave the list, those of a running one and plain sessions stay', () => {
  const team = (runId: string) => ({ team: { runId, teamId: 't', name: 'Team', member: 'lead' } }) as never;
  const sessions = [{ id: 'a', ...team('old') }, { id: 'b', ...team('live') }, { id: 'c' }] as { id: string; team?: never; state?: never }[];
  const kept = outsideEndedRuns(sessions, [{ id: 'old', ended: true }, { id: 'live' }]);
  assert.deepEqual(kept.map((session) => session.id), ['b', 'c']);
});

test('a resting session of a run no longer kept leaves the list, a live one stays', () => {
  const team = { runId: 'gone', teamId: 't', name: 'Team', member: 'm1' };
  const sessions = [{ id: 'a', team, state: 'closed' as const }, { id: 'b', team, state: 'work' as const }];
  assert.deepEqual(outsideEndedRuns(sessions, []).map((session) => session.id), ['b']);
});

test('a session its automaton hides stays out of the list, unless it asks something or failed', () => {
  const sessions = [
    { id: 'shown', state: 'wait' as const },
    { id: 'quiet', state: 'work' as const, hidden: true as const },
    { id: 'resting', state: 'wait' as const, hidden: true as const },
    { id: 'asks', state: 'perm' as const, hidden: true as const },
    { id: 'failed', state: 'error' as const, hidden: true as const },
  ];
  assert.deepEqual(outsideEndedRuns(sessions, []).map((session) => session.id), ['shown', 'asks', 'failed']);
  assert.deepEqual(sessions.filter(notHidden).map((session) => session.id), ['shown', 'asks', 'failed']);
});

test('moving one card keeps the lead, the launch and the other agents where they were', () => {
  const member = (id: string, after: string[] = []) => ({ id, name: id, job: '', command: '', prompt: '', model: '', effort: '' as const, after });
  const team: TeamInput = { ...DEFAULT_TEAM, name: 'T', cwd: '/x', lead: { ...DEFAULT_TEAM.lead, name: 'Lou' }, members: [member('m1'), member('m2'), member('m3', ['m1'])] };
  const before = flowSpots(team);
  const moved = placeMember(team, 'm1', { x: -400, y: 900 });
  const after = flowSpots(moved);
  assert.deepEqual(after.get('m1'), { x: -400, y: 900 });
  for (const id of [LEAD, FLOW_START, 'm2', 'm3']) assert.deepEqual(after.get(id), before.get(id), id);
  const parsed = parseTeamInput(moved);
  assert.ok('input' in parsed && parsed.input.start);
});

test('memberSpan times a step of a run from the room: from its start to its end, or since its start while it works', () => {
  const run: TeamRun = {
    id: 'run00001', teamId: 'team0001', teamName: 'T', at: 1_000, task: '', members: [
      { memberId: 'a', step: 'done' }, { memberId: 'b', step: 'done', verdict: 'ko' }, { memberId: 'c', step: 'started' }, { memberId: 'd', step: 'waiting' },
    ],
    feed: [
      { id: 1, at: 61_000, kind: 'done', members: ['a'] }, { id: 2, at: 61_000, kind: 'unlock', members: ['b'] },
      { id: 3, at: 301_000, kind: 'ko', from: 'b', text: 'red' }, { id: 4, at: 400_000, kind: 'unlock', members: ['c'] },
    ],
  };
  assert.deepEqual(memberSpan(run, run.members[0]), { from: 1_000, to: 61_000 });
  assert.deepEqual(memberSpan(run, run.members[1]), { from: 61_000, to: 301_000 });
  assert.deepEqual(memberSpan(run, run.members[2]), { from: 400_000 });
  assert.deepEqual(memberSpan(run, run.members[3]), {});
  assert.deepEqual(memberSpan({ ...run, feed: [] }, run.members[0], { state: 'wait', stateSince: 90_000 }), { from: 1_000, to: 90_000 }, 'one who spoke has no done post: its session says');
});

test('lastSentence keeps the last plain sentence of what an agent said, cut short', () => {
  assert.equal(lastSentence('Tests run. **All green**, merged in `main`.'), 'All green, merged in main.');
  assert.equal(lastSentence(''), '');
  assert.equal(lastSentence('a'.repeat(200), 20).length, 20);
});

test('uprightSpots stacks the lead, the launch and each step in one centred column, parallel steps side by side', () => {
  const spots = uprightSpots(team([member('a'), member('b', ['a']), member('c', ['a']), member('d', ['b', 'c'])]));
  const centre = (id: string) => spots.get(id)!.x + NODE_SIZE.width / 2;
  for (const id of [LEAD, FLOW_START, 'a', 'd']) assert.equal(centre(id), 0, id);
  assert.equal(centre('b'), -centre('c'));
  assert.equal(spots.get('b')!.y, spots.get('c')!.y);
  const order = [LEAD, FLOW_START, 'a', 'b', 'd'].map((id) => spots.get(id)!.y);
  assert.deepEqual([...order].sort((x, y) => x - y), order);
});

test('runViewport keeps a run between 0.85 and 1, centred, from the top when it is taller than the panel', () => {
  const bounds = spotsBounds(uprightSpots(team([member('a'), member('b', ['a']), member('c', ['b'])])));
  const narrow = runViewport(bounds, { width: 420, height: 500 });
  assert.equal(narrow.zoom, 0.85);
  assert.equal(narrow.y, 64);
  assert.equal(Math.round(narrow.x + (bounds.left + bounds.width / 2) * narrow.zoom), 210);
  assert.equal(runViewport(bounds, { width: 1200, height: 1400 }).zoom, 1);
  const wide = spotsBounds(uprightSpots(team([member('a'), member('b', ['a']), member('c', ['a']), member('d', ['a'])])));
  assert.equal(runViewport(wide, { width: 360, height: 900 }).zoom, 0.85);
});

test('adds an agent after one, inserts one on a link, and sets a pause that keeps its name only while on', () => {
  const blank = (id: string, after: string[] = []): TeamMember => ({ id, name: id, job: '', command: '', prompt: '', model: '', effort: '', after });
  const team: TeamInput = { ...DEFAULT_TEAM, members: [blank('m1'), blank('m2', ['m1'])] };
  assert.deepEqual(addAfter(team, 'm2', blank('m3')).members.at(-1)!.after, ['m2']);
  assert.deepEqual(addAfter(team, FLOW_START, blank('m3')).members.at(-1)!.after, []);
  const between = insertBetween(team, 'm1', 'm2', blank('m3'));
  assert.deepEqual(between.members.find((each) => each.id === 'm2')!.after, ['m3']);
  assert.deepEqual(between.members.find((each) => each.id === 'm3')!.after, ['m1']);
  const pinned = placeMember(team, 'm1', { x: 0, y: 0 });
  const moved = insertBetween(pinned, 'm1', 'm2', blank('m3'));
  const at = flowSpots(pinned).get('m2')!;
  assert.deepEqual(moved.members.find((each) => each.id === 'm3')!.spot, at);
  assert.ok(moved.members.find((each) => each.id === 'm2')!.spot!.x > at.x);
  const paused = withWait(team, 'm2', newWait(team, 'm2', 'you'));
  assert.deepEqual(paused.members[1].wait, { kind: 'you' });
  const named = withWait(paused, 'm2', { kind: 'you', label: 'Review' });
  assert.deepEqual(parseTeamInput({ ...named, name: 'Team', cwd: '/work', lead: { ...named.lead, name: 'Nora' } }).input?.members[1].wait, { kind: 'you', label: 'Review' });
  assert.equal(withWait(named, 'm2', undefined).members[1].wait, undefined);
  assert.deepEqual(newWait(team, 'm2', 'pullRequest'), { kind: 'pullRequest', event: 'merged', from: 'm1' });
});

test('links a KO output to another agent, once, and forgets it with the agent', () => {
  const blank = (id: string, after: string[] = []): TeamMember => ({ id, name: id, job: '', command: '', prompt: '', model: '', effort: '', after });
  const team: TeamInput = { ...DEFAULT_TEAM, members: [blank('m1'), blank('m2', ['m1']), blank('m3')] };
  const routed = linkKo(team, 'm2', 'm1')!;
  assert.deepEqual(routed.members[0].afterKo, ['m2']);
  assert.equal(linkKo(routed, 'm2', 'm1'), null);
  assert.equal(linkKo(team, 'm2', 'm2'), null);
  assert.equal(linkKo(team, 'm1', 'm2'), null);
  assert.equal(linkKo(routed, 'm1', 'm2'), null);
  assert.deepEqual(withoutMember(withWait(team, 'm2', { kind: 'pullRequest', event: 'merged', from: 'm1' }), 'm1').members[0].wait, { kind: 'you' });
  assert.equal(unlinkKo(routed, 'm2', 'm1').members[0].afterKo, undefined);
  const waiting = withWait(routed, 'm3', { kind: 'pullRequest', event: 'merged', from: 'm2' });
  const gone = withoutMember({ ...waiting, members: waiting.members.map((each) => (each.id === 'm3' ? { ...each, after: ['m1', 'm2'] } : each)) }, 'm2');
  assert.equal(gone.members[0].afterKo, undefined);
  assert.deepEqual(gone.members[1].wait, { kind: 'pullRequest', event: 'merged', from: 'm1' });
});

test('flowSpots keeps an agent on the row of the one it follows', () => {
  const spots = flowSpots(team([member('a'), member('b'), member('c', ['b']), member('d', ['c', 'a'])]));
  assert.equal(spots.get('c')!.y, spots.get('b')!.y);
  assert.equal(spots.get('d')!.y, spots.get('c')!.y);
});

test('flowSpots puts an agent that waits for nobody just before the one it feeds', () => {
  const spots = flowSpots(team([member('a'), member('b', ['a']), member('q'), member('c', ['b', 'q'])]));
  assert.equal(spots.get('q')!.x, spots.get('b')!.x);
});

const progressSession = (id: string, extra: object = {}) => ({ id, state: 'wait', turns: 1, permissions: [], subagents: [], lastSeq: 1, stateSince: 0, createdAt: 0, ...extra }) as unknown as SessionInfo;
const progressRun = (members: TeamRun['members'], extra: Partial<TeamRun> = {}): TeamRun => {
  const own = (id: string, after: string[], afterKo?: string[]) => ({ id, name: id, job: '', command: '', prompt: '', model: '', effort: '' as const, after, ...(afterKo ? { afterKo } : {}) });
  return {
    id: 'run1', teamId: 't', teamName: 'T', at: 0, task: '', leadSessionId: 'lead', members, ...extra,
    crew: { cwd: '/x', permissionMode: 'auto', language: 'fr', agents: {}, lead: { ...DEFAULT_TEAM.lead, name: 'Lead' }, members: [own('dev', [], ['review']), own('review', ['dev']), own('qa', ['review'])] },
  };
};
const reasonOf = (run: TeamRun, ...sessions: SessionInfo[]) => runProgress(run, Object.fromEntries(sessions.map((each) => [each.id, each])), { lead: 1 }).reason;

test('an agent that finished its turn never makes the run done while the others go on', () => {
  const run = progressRun([{ memberId: 'dev', step: 'done', sessionId: 'd' }, { memberId: 'review', step: 'started', sessionId: 'r' }, { memberId: 'qa', step: 'waiting' }]);
  assert.equal(reasonOf(run, progressSession('lead'), progressSession('d'), progressSession('r', { state: 'work' })), 'working');
});

test('a KO is the user\'s only when no agent takes it back', () => {
  const ko = { memberId: 'review', step: 'done' as const, verdict: 'ko' as const, reason: 'red', sessionId: 'r' };
  const taken = progressRun([{ memberId: 'dev', step: 'started', returnTo: 'review', sentBack: 1, sessionId: 'd' }, ko, { memberId: 'qa', step: 'waiting' }]);
  assert.equal(reasonOf(taken, progressSession('lead'), progressSession('d', { state: 'work' }), progressSession('r')), 'working');
  const left = progressRun([{ memberId: 'dev', step: 'done', sessionId: 'd' }, ko, { memberId: 'qa', step: 'waiting' }]);
  assert.equal(reasonOf(left, progressSession('lead'), progressSession('d'), progressSession('r')), 'ko');
  assert.equal(reasonOf(left, progressSession('lead', { state: 'work' }), progressSession('d'), progressSession('r')), 'working', 'the lead is deciding');
  assert.equal(reasonOf({ ...left, halted: true }, progressSession('lead')), 'ko');
});

test('an agent quiet without a verdict waits for the user, or for the pull request it watches', () => {
  const run = progressRun([{ memberId: 'dev', step: 'started', nudged: true, sessionId: 'd' }, { memberId: 'review', step: 'waiting' }, { memberId: 'qa', step: 'waiting' }]);
  assert.equal(reasonOf(run, progressSession('lead'), progressSession('d')), 'answer');
  assert.equal(reasonOf(run, progressSession('lead'), progressSession('d', { pullRequests: [{ watched: true, state: 'open' }] })), 'waiting');
});

test('a run is finished once every agent is, until the lead\'s last words are read', () => {
  const run = progressRun([{ memberId: 'dev', step: 'done' }, { memberId: 'review', step: 'done' }, { memberId: 'qa', step: 'done' }]);
  assert.equal(reasonOf(run, progressSession('lead', { lastSeq: 2 })), 'finished');
  assert.equal(reasonOf(run, progressSession('lead')), 'resting');
});

test('the agents a KO sent back are read from the posts after it, up to its next KO', () => {
  const posts = [
    { id: 1, at: 1, kind: 'ko', from: 'review', text: 'red' }, { id: 2, at: 2, kind: 'sentBack', from: 'review', members: ['dev'] },
    { id: 3, at: 3, kind: 'ko', from: 'review', text: 'still red' }, { id: 4, at: 4, kind: 'sentBack', members: ['dev'] },
  ] as const;
  assert.deepEqual(koTakenBy(posts as never, 0), ['dev']);
  assert.deepEqual(koTakenBy(posts as never, 2), []);
  assert.deepEqual(koTakenBy(posts as never, 1), []);
});

const scriptRun = (step: TeamRun['members'][number]['step'], more: Partial<TeamRun['members'][number]> = {}): TeamRun => ({
  id: 'run00001', teamId: 'team0001', teamName: 'T', at: 1_000, task: '', members: [{ memberId: 'm1', step, script: { code: null, ms: 0, output: '' }, ...more }, { memberId: 'm2', step: 'waiting' }],
});

test('a run whose only live step is a script is working, not resting', () => {
  const run = scriptRun('started');
  assert.deepEqual(runProgress(run, {}, {}), { reason: 'working', members: [] });
  assert.equal(runState(run, {}, {}), 'working');
  assert.ok(scriptRuns(run.members[0]!));
  assert.ok(!scriptRuns({ memberId: 'm2', step: 'started', sessionId: 's' }), 'an agent is read from its session');
  assert.ok(!scriptRuns(scriptRun('done').members[0]!));
});

test('a script step is timed by its own run: since it started, then for as long as it took', () => {
  const running = scriptRun('started', { startedAt: 5_000 });
  assert.deepEqual(memberSpan(running, running.members[0]!), { from: 5_000 });
  const done = scriptRun('done', { startedAt: 5_000, verdict: 'ok', script: { code: 0, ms: 2_000, output: '' } });
  assert.deepEqual(memberSpan(done, done.members[0]!), { from: 5_000, to: 7_000 });
});

test('a script step shows how its last run ended, never the empty one of a run that goes on or was cut', () => {
  const ended = { code: 1, ms: 40, output: 'red' };
  assert.deepEqual(scriptEnd(scriptRun('done', { verdict: 'ko', script: ended }).members[0]), ended);
  assert.deepEqual(scriptEnd(scriptRun('waiting', { script: ended }).members[0]), ended, 'waiting to run again');
  for (const step of ['started', 'interrupted', 'failed', 'waiting'] as const) assert.equal(scriptEnd(scriptRun(step).members[0]), undefined, step);
  assert.equal(scriptEnd({ memberId: 'm2', step: 'done' }), undefined);
  assert.equal(scriptEnd(undefined), undefined);
});

test('a new script step holds nothing of a session, and is saved once it has a command', () => {
  const step = newScriptStep(team([member('m1')]), 'Script');
  assert.deepEqual(step, { id: 'm2', name: 'Script', job: '', command: '', prompt: '', model: '', effort: '', after: [], script: { command: '', minutes: 10, keys: [] } });
  const parsed = parseTeamInput(team([member('m1'), { ...step, script: { ...step.script!, command: 'npm test' } }]));
  assert.ok('input' in parsed);
  assert.equal(parsed.input.members[1]!.script!.command, 'npm test');
});

test('a pull request wait never looks at a script step, which links none', () => {
  const step: TeamMember = { ...member('m2', ['m1']), script: { command: 'ls', minutes: 1, keys: [] } };
  const flow = team([member('m1'), step, member('m3', ['m2'])]);
  assert.deepEqual(newWait(flow, 'm3', 'pullRequest'), { kind: 'pullRequest', event: 'merged', from: 'm1' });
  assert.deepEqual(newWait(team([member('m1'), step, member('m3', ['m2', 'm1'])]), 'm3', 'pullRequest'), { kind: 'pullRequest', event: 'merged', from: 'm1' });
});

test('only the post of a script step\'s last run carries how it ended: older ones are their words alone', () => {
  const ended = { code: 0, ms: 40, output: 'all green\n' };
  const run = { ...scriptRun('done', { script: ended }), feed: [
    { id: 1, at: 1, kind: 'say' as const, from: 'm1', text: 'all green' },
    { id: 2, at: 2, kind: 'say' as const, from: 'm2', text: 'all green' },
    { id: 3, at: 3, kind: 'say' as const, from: 'm1', text: 'all green' },
  ] };
  assert.equal(postOutcome(run, run.feed[0]!), undefined, 'an earlier run of the same script');
  assert.equal(postOutcome(run, run.feed[1]!), undefined, 'not a script step');
  assert.deepEqual(postOutcome(run, run.feed[2]!), ended);
  const again = { ...run, members: scriptRun('done', { script: { code: 0, ms: 9, output: '' } }).members };
  assert.equal(postOutcome(again, again.feed[2]!), undefined, 'the last run wrote nothing: this post is the one before');
});

test('linkRefusal says why a KO link cannot be made', () => {
  const base = team([member('dev'), member('qa', ['dev']), { ...member('fix'), afterKo: ['qa'] }, member('ship')]);
  assert.equal(linkRefusal(base, 'ship', 'dev', true), null);
  assert.equal(linkRefusal(base, 'qa', 'dev', true), null);
  assert.equal(linkRefusal(base, 'dev', 'dev', true), 'self');
  assert.equal(linkRefusal(base, 'dev', LEAD, true), 'place');
  assert.equal(linkRefusal(base, 'dev', FLOW_START, true), 'place');
  assert.equal(linkRefusal(base, 'dev', 'gone', true), 'place');
  assert.equal(linkRefusal(base, FLOW_START, 'dev', true), 'place');
  assert.equal(linkRefusal(base, LEAD, 'dev', true), 'place');
  assert.equal(linkRefusal(base, 'qa', 'fix', true), 'linked');
  assert.equal(linkRefusal(base, 'dev', 'qa', true), 'next');
  assert.equal(linkRefusal(base, 'fix', 'qa', true), 'swap');
});

test('linkRefusal says why an OK link cannot be made, Launch keeping its own rule', () => {
  const base = team([member('a'), member('b', ['a']), member('c', ['b']), { ...member('fix'), afterKo: ['c'] }]);
  assert.equal(linkRefusal(base, 'a', 'c', false), null);
  assert.equal(linkRefusal(base, FLOW_START, 'b', false), null);
  assert.equal(linkRefusal(base, 'a', 'a', false), 'self');
  assert.equal(linkRefusal(base, 'a', LEAD, false), 'place');
  assert.equal(linkRefusal(base, FLOW_START, LEAD, false), 'place');
  assert.equal(linkRefusal(base, 'gone', 'a', false), 'place');
  assert.equal(linkRefusal(base, 'a', 'b', false), 'linked');
  assert.equal(linkRefusal(base, 'c', 'a', false), 'loop');
  assert.equal(linkRefusal(base, 'c', 'fix', false), 'ko');
});

test('moveKo gives the KO to another step, or nothing when it is refused', () => {
  const base = team([member('dev'), member('plan'), member('qa', ['dev'])]);
  const sent = moveKo(base, 'qa', undefined, 'dev')!;
  assert.deepEqual(sent.members[0].afterKo, ['qa']);
  const moved = moveKo(sent, 'qa', 'dev', 'plan')!;
  assert.equal(moved.members[0].afterKo, undefined);
  assert.deepEqual(moved.members[1].afterKo, ['qa']);
  assert.equal(moveKo(sent, 'qa', 'dev', 'qa'), null);
  assert.deepEqual(moveKo(sent, 'qa', 'dev', 'dev')!.members[0].afterKo, ['qa']);
});

test('a KO link replaces the choice made before: Go on no longer starts the next steps', () => {
  const base = team([member('dev'), { ...member('qa', ['dev']), onKo: 'continue' }, member('ship', ['qa']), member('fix')]);
  const sent = moveKo(base, 'qa', undefined, 'fix')!;
  assert.equal(sent.members[1].onKo, undefined);
  const live = [{ memberId: 'dev', step: 'done' }, { memberId: 'qa', step: 'done', verdict: 'ko' }, { memberId: 'ship', step: 'waiting' }, { memberId: 'fix', step: 'waiting' }] as TeamRun['members'];
  assert.deepEqual(nextSteps(sent, live).start, ['fix']);
});

test('addressedParts sets apart each paragraph that opens on a name', () => {
  const names = ['Julien', 'Review', 'QA'];
  assert.deepEqual(addressedParts('Fini.\n\nTests ok.\n\n@Julien un choix.\n\nSa suite.\n\n@Review relis. @QA teste.', names), ['Fini.\n\nTests ok.', '@Julien un choix.\n\nSa suite.', '@Review relis. @QA teste.']);
  assert.deepEqual(addressedParts('@Review relis.', names), ['@Review relis.']);
  assert.deepEqual(addressedParts('Voir @QA.\n\n@inconnu rien.\n@QA même paragraphe.', names), ['Voir @QA.\n\n@inconnu rien.\n@QA même paragraphe.']);
  assert.deepEqual(addressedParts('```\na\n\n@QA code\n```\n\n@QA vrai', names), ['```\na\n\n@QA code\n```', '@QA vrai']);
});

test('handedIn gives an agent\'s last words whole, not the file or the page it sent after', () => {
  const report = `${'line\n'.repeat(300)}end`;
  const feed: TeamPost[] = [
    { id: 1, at: 1, kind: 'say', from: 'a', text: 'first' }, { id: 2, at: 2, kind: 'say', from: 'a', text: report },
    { id: 3, at: 3, kind: 'message', from: 'a', text: 'the shot', files: [{ title: 'a.png', stored: null, image: true, size: 1 }] }, { id: 4, at: 4, kind: 'say', from: 'b', text: 'other' },
  ];
  const run = { id: 'r', teamId: 't', teamName: 'T', at: 1, task: '', members: [], feed };
  assert.equal(handedIn(run, 'a'), report);
  assert.equal(handedIn(run, 'c'), undefined);
});

test('roomPages lists the pages the agents published, the latest first, with Snowkite\'s copy', () => {
  const page = (id: number, name: string): TeamPost => ({ id, at: id, kind: 'message', from: 'a', page: { title: name, url: `https://claude.ai/artifact/${name}`, stored: `${name}.html`, bundle: null } });
  assert.deepEqual(roomPages([page(1, 'one'), { id: 2, at: 2, kind: 'say', from: 'a', text: 'x' }, page(3, 'two')]), [
    { url: 'https://claude.ai/artifact/two', title: 'two', copy: '/attachments/two.html' }, { url: 'https://claude.ai/artifact/one', title: 'one', copy: '/attachments/one.html' },
  ]);
});

test('a card stands for the agents that may come, between the one that adds them and those that follow', () => {
  const base: TeamInput = { ...DEFAULT_TEAM, name: 'T', cwd: '/w', lead: { ...DEFAULT_TEAM.lead, name: 'Nora' }, members: [member('scout'), { ...member('review', ['scout']), uprightSpot: { x: 40, y: 300 } }] };
  const team = withRecruit(base, 'scout', { max: 4, models: ['opus'] });
  assert.deepEqual(team.members[1].uprightSpot, { x: 40, y: 424 });
  assert.deepEqual(withRecruit(team, 'scout', undefined).members[1].uprightSpot, { x: 40, y: 300 });
  assert.deepEqual(withRecruitPlaces(team).members.map((each) => [each.id, each.after]), [['scout', []], ['scout+', ['scout']], ['review', ['scout+']]]);
  assert.equal(withRecruitPlaces(base), base);
  const live = (step: 'started' | 'done') => withRecruitPlaces(team, { members: [{ memberId: 'scout', step }] }).members.length;
  assert.deepEqual([live('started'), live('done')], [3, 2]);
  const added = { ...team, members: [...team.members, ...['r1', 'r2', 'r3'].map((id) => ({ ...member(id, ['scout']), recruitedBy: 'scout' }))] };
  const grouped = withRecruitGroups(withRecruitPlaces({ ...added, members: added.members.map((each) => (each.id === 'review' ? { ...each, after: ['r1', 'r2', 'r3'] } : each)) }, { members: [{ memberId: 'scout', step: 'done' }] }));
  assert.deepEqual(grouped.members.find((each) => each.id === 'review')!.after, ['scout+']);
  const { spots, groups } = runUprightSpots(grouped, new Map([['r1', 130]]));
  const group = { ...spots.get('scout+')!, ...groups.get('scout+')! };
  for (const id of ['r1', 'r2', 'r3']) {
    const { x, y } = spots.get(id)!;
    assert.ok(x > group.x && x + NODE_SIZE.width < group.x + group.width && y > group.y && y + 66 < group.y + group.height, id);
  }
  assert.ok(spots.get('r3')!.y >= spots.get('r1')!.y + 130, 'a taller card pushes the next row');
  assert.ok(spots.get('review')!.y > group.y + group.height);
});

test('a pipeline keeps the places of the agents that may come', () => {
  const raw = (others: number) => ({ name: 'T', cwd: '/w', lead: { name: 'Nora' }, members: [{ id: 'scout', name: 'Scout', recruit: { models: ['opus', 'opus', 3] }, recruitedBy: 'x' }, ...Array.from({ length: others }, (_, at) => ({ name: `A${at}` }))] });
  const read = parseTeamInput(raw(7));
  assert.ok('input' in read);
  assert.deepEqual(read.input.members[0].recruit, { max: 4, models: ['opus'] });
  assert.equal(read.input.members[0].recruitedBy, undefined);
  assert.deepEqual(parseTeamInput(raw(8)), { error: 'tooMany' });
});

test('an agent added during the run that failed waits for the user, a step of the pipeline does not', () => {
  const crew = { members: [{ ...member('dev'), recruitedBy: 'scout' }, member('qa')] } as unknown as TeamRun['crew'];
  const run = (memberId: string) => ({ id: 'r', teamId: 't', teamName: 'T', at: 1, task: '', crew, members: [{ memberId, step: 'failed' }] }) as TeamRun;
  assert.equal(runProgress(run('dev'), {}, {}).reason, 'interrupted');
  assert.equal(runProgress(run('qa'), {}, {}).reason, 'failed');
});

test('a step beside another starts with it, and is waited for with it', () => {
  const pipeline = team([member('plan'), member('front', ['plan']), member('review', ['front'])]);
  const next = addBeside(pipeline, 'front', member('back'));
  assert.deepEqual(next.members.map(({ id, after }) => [id, after]), [['plan', []], ['front', ['plan']], ['review', ['front', 'back']], ['back', ['plan']]]);
  assert.equal(addBeside(pipeline, 'gone', member('back')), pipeline);
});
