import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  DEFAULT_PRE_REVIEW, diffHashes, maxRisk, movedFiles, parsePreReviewAnswer, parsePreReviewSettings, parsePullRequestPreReview, parseReviewMark, parseStoredPreReview, pickReviewer,
  PRE_REVIEW_WHEN, preReviewStarts,
} from './pre-review.ts';

describe('the pre-review settings', () => {
  it('keep what is valid and give the defaults for the rest', () => {
    assert.equal(parsePreReviewSettings(undefined), null);
    assert.deepEqual(parsePreReviewSettings({}), DEFAULT_PRE_REVIEW);
    assert.deepEqual(parsePreReviewSettings({ when: 'onDemand', reviewer: 'gemini', capUsd: 0.5 }), { when: 'onDemand', reviewer: 'gemini', capUsd: 0.5 });
    assert.deepEqual(parsePreReviewSettings({ when: 'always', reviewer: 'nobody', capUsd: 3 }), DEFAULT_PRE_REVIEW);
    assert.deepEqual(parsePreReviewSettings({ when: 'onPullRequest', reviewer: 'auto' }), { when: 'onPullRequest', reviewer: 'auto', capUsd: 0.2 });
  });

  it('run once a pull request is linked, by Claude, up to 0.20 $, by default', () => {
    assert.deepEqual(DEFAULT_PRE_REVIEW, { when: 'onPullRequest', reviewer: 'claude', capUsd: 0.2 });
    assert.deepEqual(parsePreReviewSettings({}), { when: 'onPullRequest', reviewer: 'claude', capUsd: 0.2 });
  });

  it('are offered in the order Never, once a PR is linked, end of turn, on demand', () => {
    assert.deepEqual(PRE_REVIEW_WHEN, ['never', 'onPullRequest', 'turnEnd', 'onDemand']);
  });

  it('keep the reviewer chosen when the stored settings say so', () => {
    assert.equal(parsePreReviewSettings({ reviewer: 'codex' })?.reviewer, 'codex');
    assert.equal(parsePreReviewSettings({ reviewer: 'auto' })?.reviewer, 'auto');
  });

  it('keep the end of a turn when the stored settings say so', () => {
    assert.equal(parsePreReviewSettings({ when: 'turnEnd' })?.when, 'turnEnd');
  });
});

describe('who reviews', () => {
  it('Claude by default and in auto when it is there, even for a session that runs on Claude', () => {
    assert.equal(pickReviewer('claude', 'claude', ['claude', 'codex']), 'claude');
    assert.equal(pickReviewer('auto', 'claude', ['codex', 'claude']), 'claude');
    assert.equal(pickReviewer('auto', 'codex', ['codex', 'claude']), 'claude');
    assert.equal(pickReviewer('claude', 'claude', ['gemini', 'codex']), 'codex', 'Claude missing: Codex');
  });

  it('Codex when it is ready, else the next agent ready', () => {
    assert.equal(pickReviewer('auto', 'claude', ['gemini', 'codex']), 'codex');
    assert.equal(pickReviewer('auto', 'claude', ['kimi', 'gemini']), 'gemini');
  });

  it('never the agent the session runs on, even when chosen', () => {
    assert.equal(pickReviewer('auto', 'codex', ['codex', 'opencode']), 'opencode');
    assert.equal(pickReviewer('codex', 'codex', ['codex', 'gemini']), 'gemini');
    assert.equal(pickReviewer('auto', 'codex', ['codex']), null);
  });

  it('the agent chosen when it is ready, else the default order', () => {
    assert.equal(pickReviewer('gemini', 'claude', ['codex', 'gemini']), 'gemini');
    assert.equal(pickReviewer('gemini', 'claude', ['codex']), 'codex');
    assert.equal(pickReviewer('auto', 'claude', []), null);
  });
});

describe('when the pre-review of a pull request starts', () => {
  const base = { when: 'onPullRequest' as const, cause: 'pullRequest' as const, changedFiles: 2, running: false, reviewer: 'claude' as const, untrusted: false, automated: false };

  it('once linked when set so, and not in the other modes', () => {
    assert.deepEqual(preReviewStarts(base), { start: true });
    for (const when of ['turnEnd', 'onDemand'] as const) assert.deepEqual(preReviewStarts({ ...base, when }), { start: false, why: 'notNow' });
    assert.deepEqual(preReviewStarts({ ...base, when: 'never' }), { start: false, why: 'off' });
  });

  it('never in an untrusted folder nor for an automated run, while the button still works in that mode', () => {
    assert.deepEqual(preReviewStarts({ ...base, untrusted: true }), { start: false, why: 'untrusted' });
    assert.deepEqual(preReviewStarts({ ...base, automated: true }), { start: false, why: 'automated' });
    assert.deepEqual(preReviewStarts({ ...base, cause: 'demand' }), { start: true });
    assert.deepEqual(preReviewStarts({ ...base, cause: 'turnEnd' }), { start: false, why: 'notNow' });
  });

  it('a stored review by Claude of a pull request, and the mark kept on the link, are read back', () => {
    const review = { id: 'r1', by: 'claude', at: 1, turn: 2, status: 'done', risk: 'high', points: [], added: 3, removed: 1, files: 1, pullRequest: { url: 'https://github.com/a/b/pull/3', number: 3, head: 'abc123' } };
    assert.deepEqual(parseStoredPreReview(review), review);
    assert.equal(parseStoredPreReview({ ...review, pullRequest: { url: 'javascript:alert(1)', number: 3 } })?.pullRequest, undefined);
    assert.deepEqual(parsePullRequestPreReview({ id: 'r1', head: 'abc123', status: 'capped', risk: 'medium', points: 9 }), { id: 'r1', head: 'abc123', status: 'capped', risk: 'medium', points: 5 });
    assert.equal(parsePullRequestPreReview({ id: 'r1', head: 'abc', status: 'running', points: 0 }), undefined);
  });
});

describe('when a pre-review starts', () => {
  const base = { when: 'turnEnd' as const, cause: 'turnEnd' as const, changedFiles: 2, running: false, reviewer: 'codex' as const, untrusted: false, automated: false };

  it('at a turn\'s end that changed files, when set to the end of turns', () => {
    assert.deepEqual(preReviewStarts(base), { start: true });
    assert.deepEqual(preReviewStarts({ ...base, changedFiles: 0 }), { start: false, why: 'nothingNew' });
  });

  it('only on demand when set so, never when off', () => {
    assert.deepEqual(preReviewStarts({ ...base, when: 'onDemand' }), { start: false, why: 'notNow' });
    assert.deepEqual(preReviewStarts({ ...base, when: 'onDemand', cause: 'demand' }), { start: true });
    assert.deepEqual(preReviewStarts({ ...base, when: 'never', cause: 'demand' }), { start: false, why: 'off' });
  });

  it('never twice at once, without another agent, in an untrusted folder, nor at the end of an automated run', () => {
    assert.deepEqual(preReviewStarts({ ...base, running: true }), { start: false, why: 'running' });
    assert.deepEqual(preReviewStarts({ ...base, reviewer: null }), { start: false, why: 'noReviewer' });
    assert.deepEqual(preReviewStarts({ ...base, untrusted: true }), { start: false, why: 'untrusted' });
    assert.deepEqual(preReviewStarts({ ...base, automated: true }), { start: false, why: 'automated' });
    assert.deepEqual(preReviewStarts({ ...base, automated: true, cause: 'demand' }), { start: true });
  });
});

describe('what moved since the last review', () => {
  it('the files whose diff is new or changed', () => {
    const before = diffHashes([{ path: '/w/a.ts', patch: '@@ -1 +1 @@\n-a\n+b\n', added: 1, removed: 1 }, { path: '/w/b.ts', patch: '@@ x', added: 1, removed: 0 }]);
    const now = diffHashes([{ path: '/w/a.ts', patch: '@@ -1 +1 @@\n-a\n+b\n', added: 1, removed: 1 }, { path: '/w/b.ts', patch: '@@ y', added: 1, removed: 0 }, { path: '/w/c.ts', patch: '@@ z', added: 2, removed: 0 }]);
    assert.deepEqual(movedFiles(now, before), ['/w/b.ts', '/w/c.ts']);
    assert.deepEqual(movedFiles(now, undefined), ['/w/a.ts', '/w/b.ts', '/w/c.ts']);
    assert.deepEqual(movedFiles(before, before), []);
  });
});

describe('the reviewer\'s answer', () => {
  it('reads the JSON asked for, its points with their path and line', () => {
    const answer = parsePreReviewAnswer('{"risk":"medium","points":[{"path":"server/stripe.ts","line":88,"text":"Not in the transaction."},{"path":"server/stripe.test.ts","text":"No test for a double event."}]}');
    assert.deepEqual(answer, { risk: 'medium', points: [{ text: 'Not in the transaction.', path: 'server/stripe.ts', line: 88 }, { text: 'No test for a double event.', path: 'server/stripe.test.ts' }] });
  });

  it('finds the JSON in a fenced block or among other words, with the usual synonyms', () => {
    const fenced = parsePreReviewAnswer('Here it is:\n```json\n{"risk": "HIGH", "issues": [{"file": "a/src/x.ts:12", "message": "Drops the user\'s data."}]}\n```\nDone.');
    assert.deepEqual(fenced, { risk: 'high', points: [{ text: 'Drops the user\'s data.', path: 'src/x.ts', line: 12 }] });
    const loose = parsePreReviewAnswer('Sure. {"risk": "faible", "points": []} That is all.');
    assert.deepEqual(loose, { risk: 'low', points: [] });
  });

  it('keeps five points at most, one line each, and no path outside the folder', () => {
    const many = Array.from({ length: 8 }, (_, index) => ({ path: index === 0 ? '../../etc/passwd' : index === 1 ? '/abs/file.ts' : `f${index}.ts`, line: index + 1, text: `point\n${index}` }));
    const answer = parsePreReviewAnswer(JSON.stringify({ risk: 'low', points: many }));
    assert.equal(answer?.points.length, 5);
    assert.deepEqual(answer?.points[0], { text: 'point 0' });
    assert.deepEqual(answer?.points[1], { text: 'point 1' });
    assert.deepEqual(answer?.points[2], { text: 'point 2', path: 'f2.ts', line: 3 });
  });

  it('without JSON, a "risk: high" line still gives the risk; nothing readable gives null', () => {
    assert.deepEqual(parsePreReviewAnswer('Risk: high. The migration drops a column.'), { risk: 'high', points: [] });
    assert.equal(parsePreReviewAnswer('Looks fine to me.'), null);
    assert.equal(parsePreReviewAnswer('{"risk": "unknown"}'), null);
  });
});

describe('the risks', () => {
  it('the higher of two', () => {
    assert.equal(maxRisk('low', 'high'), 'high');
    assert.equal(maxRisk('medium', 'low'), 'medium');
    assert.equal(maxRisk(undefined, 'low'), 'low');
    assert.equal(maxRisk(undefined, undefined), undefined);
  });
});

describe('what a session keeps', () => {
  it('a stored pre-review, but not one still running when the server stopped', () => {
    const stored = { id: 'r1', by: 'codex', at: 5, turn: 4, status: 'done', risk: 'medium', points: [{ path: 'a.ts', line: 2, text: 'x' }], costUsd: 0.08, added: 10, removed: 2, files: 3, covered: { '/w/a.ts': '0a1b2c3d', '/w/b.ts': 'nope' } };
    assert.deepEqual(parseStoredPreReview(stored), { ...stored, covered: { '/w/a.ts': '0a1b2c3d' } });
    assert.equal(parseStoredPreReview({ ...stored, status: 'running' }), undefined);
    assert.equal(parseStoredPreReview({ ...stored, by: 'someone' }), undefined);
  });

  it('a stored review mark, none without a turn', () => {
    assert.deepEqual(parseReviewMark({ added: 3, removed: 1, files: 2, turns: 2, since: 9, risk: 'high' }), { added: 3, removed: 1, files: 2, turns: 2, since: 9, risk: 'high' });
    assert.equal(parseReviewMark({ added: 3, turns: 0 }), undefined);
  });
});
