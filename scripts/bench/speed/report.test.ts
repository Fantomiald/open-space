import assert from 'node:assert/strict';
import { test } from 'node:test';
import { FIGURES, type FigureName, type Figures, type Limits } from './figures.ts';
import { judge } from './judge.ts';
import { markdown, text } from './report.ts';

const figures = (over: Partial<Figures> = {}) => ({ ...Object.fromEntries(FIGURES.map((figure) => [figure.name, 100])), 'typing-p50': 19.5, ...over }) as Figures;
const limits = { ...Object.fromEntries(FIGURES.map((figure) => [figure.name, { atLeast: 5, share: 0.25 }])), 'longest-pause': null } as Limits;
const compared = (before: Partial<Figures>, after: Partial<Figures>) => ({
  rows: judge(Array(4).fill(figures(before)), Array(4).fill(figures(after)), limits),
  rounds: 4,
  accepted: new Map<FigureName, string>(),
  refused: [] as { line: string; why: string }[],
});
const slow = () => compared({}, { 'typing-p50': 40.82 });
const lineOf = (out: string, start: string) => out.split('\n').find((line) => line.startsWith(start));

test('says first that nothing is clearly slower, then every figure', () => {
  const out = markdown(compared({}, {}));
  assert.equal(out.split('\n')[0], 'No clear slowdown');
  assert.equal(lineOf(out, '| Figure'), '| Figure | Before | After | Difference | Result |');
  assert.equal(lineOf(out, '| typing p50'), '| typing p50 | 19.5 ms | 19.5 ms | 0 ms (0%) | ok |');
  assert.equal(lineOf(out, '| pauses'), '| pauses over 50 ms | 100 | 100 | 0 (0%) | ok |');
  assert.equal(lineOf(out, '| longest pause'), '| longest pause | 100 ms | 100 ms | 0 ms (0%) | shown only |');
  assert.match(out, /To see it on your machine: `npm run speed`/);
  assert.doesNotMatch(out, /Slower on purpose/);
});

test('a slowdown is said first, with the line that accepts it', () => {
  const out = markdown(slow());
  assert.equal(out.split('\n')[0], 'Slower: typing p50, 19.5 to 40.8 ms, limit 5 ms, in 4 rounds of 4');
  assert.equal(lineOf(out, '| typing p50'), '| typing p50 | 19.5 ms | 40.8 ms | +21.3 ms (+109%) | slower |');
  assert.ok(out.includes('\nSlower on purpose: typing-p50, your reason here\n'));
});

test('an accepted slowdown shows its reason and asks for nothing more', () => {
  const report = slow();
  report.accepted.set('typing-p50', 'spelling is checked');
  const out = markdown(report);
  assert.equal(out.split('\n')[0], 'Slower on purpose: typing p50, 19.5 to 40.8 ms, limit 5 ms, in 4 rounds of 4');
  assert.match(lineOf(out, '| typing p50')!, /\| accepted: spelling is checked \|$/);
  assert.doesNotMatch(out, /your reason here/);
});

test('accepting one figure does not accept another', () => {
  const report = compared({}, { 'typing-p50': 40, memory: 200 });
  report.accepted.set('memory', 'a cache');
  assert.match(markdown(report).split('\n')[0]!, /^Slower: typing p50, /);
  assert.doesNotMatch(markdown(report).split('\n')[0]!, /memory/);
});

test('a reason from the description stays text, on one line, cut at 200 characters', () => {
  const report = slow();
  report.accepted.set('typing-p50', 'a|b <img src=x> `c` [d](e) \\| f\u001b[31m');
  const row = lineOf(markdown(report), '| typing p50')!;
  assert.ok(row.endsWith('| accepted: a\\|b \\<img src=x\\> \\`c\\` \\[d\\](e) \\\\\\| f \\[31m |'), row);
  assert.ok(!text(report).includes(String.fromCharCode(27)));
  report.accepted.set('typing-p50', 'x'.repeat(500));
  assert.ok(lineOf(markdown(report), '| typing p50')!.includes(` ${'x'.repeat(200)} |`));
});

test('refused lines are listed, as text', () => {
  const report = compared({}, {});
  report.refused.push({ line: 'Slower on purpose: <b>, x', why: 'unknown figure' });
  assert.match(markdown(report), /^- Not accepted: Slower on purpose: \\<b\\>, x \(unknown figure\)$/m);
});

test('a base at 0 gives no percentage, never NaN nor Infinity', () => {
  const out = markdown(compared({ 'pauses-over-50': 0, memory: 0 }, { 'pauses-over-50': 9 }));
  assert.equal(lineOf(out, '| pauses'), '| pauses over 50 ms | 0 | 9 | +9 | slower |');
  assert.equal(lineOf(out, '| memory'), '| memory | 0 MB | 100 MB | +100 MB | slower |');
  assert.doesNotMatch(out, /NaN|Infinity/);
});

test('the terminal gets the same in aligned columns', () => {
  const out = text(slow());
  assert.equal(out.split('\n')[0], 'Slower: typing p50, 19.5 to 40.8 ms, limit 5 ms, in 4 rounds of 4');
  assert.match(out, /^typing p50 +19\.5 ms +40\.8 ms +\+21\.3 ms \(\+109%\) +slower$/m);
  assert.match(out, /npm run speed/);
  assert.doesNotMatch(out, /[|`]/);
});

test('a base that could not be measured leaves the branch alone, with the reason', () => {
  const alone = { branch: [figures(), figures({ 'typing-p50': 21.5 })], baseError: 'no .cp-feed\nin the <page>' };
  const out = markdown(alone);
  assert.equal(out.split('\n')[0], 'The base could not be measured: no .cp-feed in the \\<page\\>');
  assert.equal(lineOf(out, '| Figure'), '| Figure | Branch |');
  assert.equal(lineOf(out, '| typing p50'), '| typing p50 | 20.5 ms |');
  assert.match(text(alone), /^typing p50 +20\.5 ms$/m);
});
