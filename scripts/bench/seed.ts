// Made up data: saved sessions, long threads for the first ones, and pipeline runs, four of them under way.
import { createHash } from 'node:crypto';
import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';

const NAMES = ['Parser', 'Router', 'Invoice', 'Search', 'Export', 'Login', 'Theme', 'Cache'];
const LONG = 8, DESK = 30, LIVE_RUNS = 4, ENDED_RUNS = 16;
const MEMBERS = ['m1', 'm2', 'm3', 'm4'];
/** the pipeline sessions start at this number: five per run, the lead first */
const TEAM = 100;

const uuid = (n: number) => {
  const h = createHash('sha256').update(`s${n}`).digest('hex');
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-4${h.slice(13, 16)}-a${h.slice(17, 20)}-${h.slice(20, 32)}`;
};
const title = (n: number) => `${NAMES[n % 8]} work, part ${n}`;

function session(n: number, work: string, now: number, extra: object = {}) {
  return { id: uuid(n), name: `${NAMES[n % 8]} ${n}`, title: title(n), cwd: work, state: 'closed', model: '', activeModel: 'claude-haiku-5-5', permissionMode: 'auto', named: true, tags: [`area-${n % 40}`], stateSince: now - n * 60_000, createdAt: now - n * 90_000, turns: 3, command: '', lastMessage: 'All the tests pass.', resumable: true, seenSeq: 100_000, ...extra };
}

const post = (now: number) => (_: unknown, i: number) => ({ id: i + 1, at: now - (300 - i) * 1000, kind: 'say', from: i % 2 ? 'm1' : 'm2', text: `Step **${i}** is done, see \`src/part-${i}.ts\` and the note for @Parser ${i}.` });

function pipelines(work: string, now: number) {
  const sessions: object[] = [];
  const runs = Array.from({ length: LIVE_RUNS + ENDED_RUNS }, (_, r) => {
    const live = r < LIVE_RUNS, runId = `run${String(r).padStart(9, '0')}`, teamId = 'team00000001';
    const member = (name: string, k: number) => {
      const n = TEAM + r * 5 + k;
      sessions.push(session(n, work, now, { state: live ? 'wait' : 'closed', team: { runId, teamId, name: `Flow ${r}`, member: name } }));
      return uuid(n);
    };
    const leadSessionId = member('lead', 0);
    const members = MEMBERS.map((memberId, k) => ({ memberId, step: live ? 'started' : 'done', sessionId: member(memberId, k + 1) }));
    const feed = Array.from({ length: live ? 200 : 100 }, post(now));
    return { id: runId, teamId, teamName: `Flow ${r}`, at: now - r * 1000, task: 'Do the work', leadSessionId, ...(live ? {} : { ended: true }), members, feed };
  });
  return { sessions, runs };
}

const answer = (turn: number, part: number) => `## Part ${turn}.${part}\n\nI read the **three files** that matter and \`total()\` adds them up as it should.\n\n- the first one reads the list\n- the second one adds, see [the notes](https://example.com/${turn})\n- the third one prints\n\n\`\`\`ts\nexport const total = (list: number[]) => list.reduce((a, b) => a + b, ${turn});\nconsole.log(total([1, 2, 3]));\n\`\`\`\n\n| file | lines |\n|---|---|\n| a.ts | ${turn} |\n| b.ts | ${part} |\n`;

function thread(n: number, now: number) {
  const lines: string[] = [];
  const add = (ev: object) => lines.push(JSON.stringify({ seq: lines.length + 1, at: now - 1e7 + lines.length * 1000, ev }));
  for (let turn = 0; turn < (n < LONG ? 130 : 60); turn++) {
    add({ k: 'start', text: `Please look at part ${turn} and tell @Router 1 what you find.` });
    for (let part = 0; part < 3; part++) {
      for (let call = 0; call < 2; call++) {
        const id = `t${n}_${turn}_${part}_${call}`;
        add({ k: 'act', who: 'chef', id, tool: 'Bash', detail: `npm test -- part-${turn}-${call}` });
        add({ k: 'act_done', who: 'chef', id, ok: true, output: { text: 'ok 12 tests passed', total: 1 } });
      }
      add({ k: 'say', who: 'chef', text: answer(turn, part) });
    }
    add({ k: 'end', ok: true, text: 'Done.', ms: 4000 });
  }
  return `${lines.join('\n')}\n`;
}

export function seed(root: string, count: number) {
  const office = path.join(root, 'office'), roots = path.join(root, 'work'), work = path.join(roots, 'app'), now = Date.now();
  for (const folder of [path.join(office, 'logs'), work, path.join(root, 'home'), path.join(root, 'tmp')]) mkdirSync(folder, { recursive: true });
  const desk = Array.from({ length: DESK }, (_, n) => session(n, work, now, { state: 'wait' }));
  const team = pipelines(work, now);
  const resting = Array.from({ length: count - desk.length - team.sessions.length }, (_, n) => session(1000 + n, work, now, { resting: true }));
  const members = MEMBERS.map((id) => ({ id, name: id.toUpperCase(), job: 'Builds', command: '', prompt: 'Build it.', model: '', effort: '', after: [] }));
  const teams = [{ id: 'team00000001', createdAt: now, name: 'Flow', note: '', cwd: work, permissionMode: 'auto', lead: { name: 'Lead', prompt: '', model: '', effort: '' }, members }];
  const save = (file: string, value: object) => writeFileSync(path.join(office, file), JSON.stringify(value));
  save('teams.json', { teams, runs: team.runs });
  save('sessions.json', { version: 1, sessions: [...desk, ...team.sessions, ...resting], commands: [] });
  save('settings.json', { onboarded: true, onboarding: 2, notifications: false, language: 'en', autoTag: false, roots: [roots], defaultFolder: work });
  for (let n = 0; n < DESK; n++) writeFileSync(path.join(office, 'logs', `${uuid(n)}.jsonl`), thread(n, now));
  return {
    office,
    roots,
    /** the two conversations open beside the pipeline room */
    open: [uuid(0), uuid(1)],
    salon: uuid(TEAM),
    /** the two open ones and six agents of the runs under way */
    writers: [0, 1, 101, 102, 103, 106, 107, 111].map(uuid),
    renamed: uuid(25),
    visited: Array.from({ length: 20 }, (_, i) => ({ id: uuid(i + 2), title: title(i + 2) })),
  };
}

export type Seeded = ReturnType<typeof seed>;
