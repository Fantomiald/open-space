import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { LoggedEvent, OfficeEvent } from '../shared/protocol.ts';
import { HANDOFF_MAX, handoffText } from './handoff.ts';
import { st } from './i18n/index.ts';
import { setCustomName } from './workers/registry.ts';

const log = (events: OfficeEvent[], from = 1): LoggedEvent[] => events.map((ev, index) => ({ seq: from + index, at: 1000 + index, ev }));

const conversation = log([
  { k: 'start', text: 'Fix the login form' },
  { k: 'say', who: 'chef', text: 'I will look at the form.' },
  { k: 'act', who: 'chef', id: 'a1', tool: 'Bash', detail: 'npm test' },
  { k: 'act_done', who: 'chef', id: 'a1', ok: true, output: { lines: ['42 passing'], total: 1 } },
  { k: 'act', who: 'chef', id: 'a2', tool: 'Edit', detail: 'src/login.ts' },
  { k: 'act', who: 'Ada', id: 'a3', tool: 'Read', detail: 'secret.ts' },
  { k: 'say', who: 'Ada', text: 'a sub-agent speaking' },
  { k: 'peer', from: 'Bob', text: 'The API changed too.' },
  { k: 'report', who: 'chef', text: 'The form is fixed.' },
  { k: 'start', text: 'Now add a test' },
]);

describe('the handoff text', () => {
  it('since null gives the whole conversation', () => {
    const text = handoffText(conversation, { since: null, from: 'claude', to: 'codex' });
    assert.ok(text.startsWith(st.handoff.fresh('Claude')));
    assert.match(text, /Utilisateur : Fix the login form/);
    assert.match(text, /Claude : I will look at the form\./);
    assert.match(text, new RegExp(st.handoff.ran('npm test').replace(/[.*+?^${}()|[\]\\]/g, '\\$&')));
    assert.match(text, new RegExp(st.handoff.changed('src/login.ts').replace(/[.*+?^${}()|[\]\\]/g, '\\$&')));
    assert.match(text, /Bob : The API changed too\./);
    assert.doesNotMatch(text, /42 passing/, 'no tool output');
    assert.doesNotMatch(text, /secret\.ts|a sub-agent speaking/, 'sub-agents are left out');
    assert.ok(text.endsWith(`Utilisateur : Now add a test\n\n${st.handoff.goOn}`));
  });

  it('a message marked with its provider is signed by it', () => {
    const text = handoffText(log([{ k: 'start', text: 'go' }, { k: 'say', who: 'chef', text: 'done here', provider: 'codex' }]), { since: null, from: 'claude', to: 'gemini' });
    assert.match(text, /Codex : done here/);
  });

  it('since keeps only what follows', () => {
    const text = handoffText(conversation, { since: 8, from: 'codex', to: 'claude' });
    assert.ok(text.startsWith(st.handoff.since('Codex')));
    assert.doesNotMatch(text, /Fix the login form/);
    assert.match(text, /Codex : The form is fixed\./);
    assert.ok(text.endsWith(st.handoff.goOnSince));
  });

  it('the last instruction of the user is kept whole, however long', () => {
    const long = `Here is the log:\n${'x'.repeat(9000)}\nEND`;
    const text = handoffText(log([{ k: 'start', text: 'old' }, { k: 'say', who: 'chef', text: 'y'.repeat(9000) }, { k: 'start', text: long }]), { since: null, from: 'claude', to: 'codex' });
    assert.ok(text.includes(long), 'not clipped');
    assert.ok(text.includes(`${'y'.repeat(4000)}…`), 'an older message is clipped');
  });

  it('nothing new gives an empty text', () => {
    assert.equal(handoffText(conversation, { since: 10, from: 'codex', to: 'claude' }), '');
  });

  it('budget cuts the oldest whole exchanges', () => {
    const many: OfficeEvent[] = [];
    for (let index = 0; index < 400; index++) many.push({ k: 'start', text: `question ${index} ${'x'.repeat(240)}` }, { k: 'say', who: 'chef', text: `answer ${index} 🎉 ${'y'.repeat(240)}` });
    const text = handoffText(log(many), { since: null, from: 'claude', to: 'codex', max: 20_000 });
    assert.ok(text.length <= 20_000, `${text.length} characters`);
    assert.match(text, /answer 399 /, 'the end is kept');
    assert.doesNotMatch(text, /question 0 /, 'the start is cut');
    assert.ok(text.includes(st.handoff.cut(0).split('0')[0]), 'the cut is said');
    for (const line of text.split('\n').filter((each) => each.startsWith('Claude : answer'))) assert.ok(line.endsWith('y'), 'no line cut in the middle');
    assert.equal(text.includes('�'), false);
    assert.equal(HANDOFF_MAX, 60_000);
  });
});

describe('the handoff of the custom agent', () => {
  it('names it as its owner did, not Custom', () => {
    setCustomName('Fake agent');
    try {
      const text = handoffText(conversation, { since: null, from: 'custom', to: 'claude' });
      assert.ok(text.startsWith(st.handoff.fresh('Fake agent')));
      assert.match(text, /Fake agent : I will look at the form\./);
    } finally { setCustomName(''); }
  });
});
