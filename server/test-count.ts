import type { TestCount } from '../shared/protocol.ts';

// biome-ignore lint/suspicious/noControlCharactersInRegex: the colors a terminal program writes
const COLORS = /\u001b\[[0-9;]*m/g;

const total = (text: string, pattern: RegExp) => [...text.matchAll(pattern)].reduce((sum, match) => sum + Number(match[1]), 0);

/** How many tests a command says passed and failed, from the summary of the usual runners (node, Jest, Vitest, Pest, PHPUnit, pytest, cargo, Mocha, Playwright); null when it has none. */
export function testCount(output: string): TestCount | null {
  const text = output.replace(COLORS, '');
  const summaries = [
    ...text.matchAll(/^\s*Tests:?\s+.*\b(?:passed|failed)\b.*$/gm), ...text.matchAll(/^test result: .*$/gm),
    ...text.matchAll(/^=+ .*\b(?:passed|failed)\b.* =+\s*$/gm), ...text.matchAll(/^\s*\d+ (?:passed \([\d.]+m?s\)|failed|passing \(.*\)|failing)\s*$/gm),
    ...text.matchAll(/^(?:#|ℹ) (?:pass|fail) \d+\s*$/gm),
  ].map((match) => match[0]).join('\n');
  if (summaries) {
    const count = { passed: total(summaries, /(\d+) pass(?:ed|ing)\b/g) + total(summaries, /(?:#|ℹ) pass (\d+)/g), failed: total(summaries, /(\d+) fail(?:ed|ing)\b/g) + total(summaries, /(?:#|ℹ) fail (\d+)/g) };
    return count.passed + count.failed ? count : null;
  }
  const allGood = /^OK \((\d+) tests?, \d+ assertions?\)/m.exec(text);
  if (allGood) return { passed: Number(allGood[1]), failed: 0 };
  const some = /^Tests: (\d+), Assertions: \d+(.*)$/m.exec(text);
  if (!some) return null;
  const failed = total(some[2], /(?:Failures|Errors): (\d+)/g);
  return { passed: Number(some[1]) - failed, failed };
}
