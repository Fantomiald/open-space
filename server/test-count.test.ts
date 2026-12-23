import assert from 'node:assert/strict';
import { it } from 'node:test';
import { testCount } from './test-count.ts';

it('counts the tests of the usual runners', () => {
  const cases: [string, number, number][] = [
    ['# tests 48\n# suites 4\n# pass 47\n# fail 1\n# cancelled 0', 47, 1],
    ['ℹ tests 3\nℹ pass 3\nℹ fail 0', 3, 0],
    ['Test Suites: 1 failed, 3 passed, 4 total\nTests:       2 failed, 46 passed, 48 total', 46, 2],
    [' Test Files  3 passed (3)\n\u001b[2m      Tests \u001b[22m \u001b[1m\u001b[32m12 passed\u001b[39m\u001b[22m (12)', 12, 0],
    ['  Tests:    1 failed, 9 passed (22 assertions)\n  Duration: 0.4s', 9, 1],
    ['OK (12 tests, 30 assertions)', 12, 0],
    ['Tests: 12, Assertions: 30, Failures: 1, Errors: 1.', 10, 2],
    ['==== 1 failed, 20 passed in 1.32s ====', 20, 1],
    ['test result: ok. 5 passed; 0 failed; 0 ignored\n\ntest result: ok. 7 passed; 0 failed; 0 ignored', 12, 0],
    ['  14 passing (32ms)\n  1 failing', 14, 1],
    ['  6 passed (3.4s)', 6, 0],
  ];
  for (const [output, passed, failed] of cases) assert.deepEqual(testCount(output), { passed, failed }, output);
});

it('says nothing of an output without a summary', () => {
  for (const output of ['', '200 text/csv', 'the login passed\nTests are next', '# pass 0\n# fail 0']) assert.equal(testCount(output), null, output);
});
