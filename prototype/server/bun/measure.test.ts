import { describe, expect, it } from 'bun:test';
import { bytesOfTop, median, percentile, serverNamed, table } from '../measure.ts';

describe('measure.ts', () => {
  it('takes the median and a percentile of what it measured', () => {
    expect(median([5, 1, 9])).toBe(5);
    expect(median([4, 2])).toBe(3);
    expect(percentile([1, 2, 3, 4, 5, 6, 7, 8, 9, 10], 95)).toBe(10);
    expect(percentile([3, 1, 2], 50)).toBe(2);
  });

  it('reads the memory top writes', () => {
    expect(bytesOfTop('PID    MEM\n123    45M+ \n')).toBe(45 * 1024 ** 2);
    expect(bytesOfTop('MEM\n1.5G\n')).toBe(1.5 * 1024 ** 3);
    expect(bytesOfTop('MEM\n912K-\n')).toBe(912 * 1024);
    expect(() => bytesOfTop('MEM\n')).toThrow();
  });

  it('knows node, bun, and any other program by its path', () => {
    expect(serverNamed('node', '/usr/bin/node').command).toBe('/usr/bin/node');
    expect(serverNamed('bun', '/usr/bin/node').command).toEndWith('out/bun/atrium');
    expect(serverNamed('/x/y/server', '/usr/bin/node')).toEqual({ command: '/x/y/server', args: [], ship: ['/x/y'] });
  });

  it('writes one column a server', () => {
    const figures = { sizeMB: 1, gzipMB: 2, firstAnswerMs: 3, idleMB: 4, writingMB: 5, delayP50Ms: 6, delayP95Ms: 7, delays: 8 };
    expect(table({ node: figures })).toContain('| size with what must ship, MB | 1 |');
  });
});
