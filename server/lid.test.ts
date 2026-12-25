import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { chmodSync, existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import { setTimeout as wait } from 'node:timers/promises';
import { batteryIsLow, type Hold, Lid, lidRule, type LidSystem, sleepIsOff, startHold } from './lid.ts';

const ON_POWER = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t12%; charging;";
const battery = (percent: number) => `Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t${percent}%; discharging;`;

function fakeMac(changes: Partial<LidSystem> = {}) {
  const mac = { off: false, allowed: true, battery: ON_POWER, holds: 0, releases: 0, forgotten: 0, now: 0 };
  const system: LidSystem = {
    allowed: () => mac.allowed,
    ask: async () => { mac.allowed = true; return true; },
    forget: async () => { mac.forgotten++; assert.equal(mac.off, false, 'given back before the rule goes'); },
    recover: async () => {},
    hold: (): Hold => {
      let end = () => {};
      const ended = new Promise<void>((resolve) => { end = resolve; });
      mac.holds++;
      mac.off = true;
      return { release: () => { mac.releases++; mac.off = false; end(); }, ended };
    },
    read: async () => ({ power: ` SleepDisabled\t\t${mac.off ? 1 : 0}\n sleep 1`, battery: mac.battery }),
    ...changes,
  };
  return { mac, lid: new Lid(system, () => mac.now), later: () => { mac.now += 60_000; } };
}

describe('the lid', () => {
  it('holds the sleep once while a session works, and gives it back', async () => {
    const { mac, lid, later } = fakeMac();
    await lid.keep(true);
    await lid.keep(true);
    later();
    await lid.keep(true);
    assert.deepEqual([mac.holds, mac.off], [1, true]);
    await lid.keep(false);
    assert.deepEqual([mac.releases, mac.off], [1, false]);
  });

  it('leaves alone a sleep another app holds, and takes over once that one lets go', async () => {
    const { mac, lid, later } = fakeMac();
    mac.off = true;
    await lid.keep(true);
    await lid.keep(false);
    assert.deepEqual([mac.holds, mac.releases, mac.off], [0, 0, true]);
    await lid.keep(true);
    mac.off = false;
    later();
    await lid.keep(true);
    assert.equal(mac.holds, 1);
  });

  it('lets the computer sleep on a low battery', async () => {
    const { mac, lid, later } = fakeMac();
    mac.battery = battery(50);
    await lid.keep(true);
    assert.equal(mac.off, true);
    mac.battery = battery(19);
    later();
    await lid.keep(true);
    assert.equal(mac.off, false);
    assert.equal(batteryIsLow(ON_POWER), false);
  });

  it('does nothing without the user’s password, nor off a Mac', async () => {
    const { mac, lid } = fakeMac({ ask: async () => false });
    mac.allowed = false;
    assert.equal(await lid.allow('?'), false);
    await lid.keep(true);
    assert.equal(mac.holds, 0);
    assert.equal(await new Lid(null).allow('?'), false);
  });

  it('gives the sleep back, then removes its rule', async () => {
    const { mac, lid } = fakeMac();
    await lid.keep(true);
    await lid.forget();
    assert.deepEqual([mac.off, mac.forgotten], [false, 1]);
  });

  it('lets root run three exact commands', () => {
    const user = 501;
    assert.equal(lidRule(user), `#${user} ALL=(root) NOPASSWD: /usr/bin/pmset -a disablesleep 1, /usr/bin/pmset -a disablesleep 0, /bin/rm -f /private/etc/sudoers.d/atrium-lid`);
    assert.equal(sleepIsOff('System-wide power settings:\n SleepDisabled\t\t1\n'), true);
    assert.equal(sleepIsOff(' SleepDisabled\t\t0\n'), false);
  });
});

describe('the process that holds it', { skip: process.platform === 'win32' }, () => {
  const setUp = () => {
    const folder = mkdtempSync(path.join(tmpdir(), 'atrium-lid-'));
    const told = path.join(folder, 'told'), sudo = path.join(folder, 'sudo'), mark = path.join(folder, 'mark');
    writeFileSync(sudo, `#!/bin/sh\necho "$*" >> '${told}'\n`);
    chmodSync(sudo, 0o755);
    const said = () => (existsSync(told) ? readFileSync(told, 'utf8').trim().split('\n') : []);
    const until = async (count: number) => { for (let i = 0; i < 100 && said().length < count; i++) await wait(50); };
    return { sudo, mark, said, until };
  };
  const OFF = '/usr/bin/pmset -a disablesleep 1', BACK = '/usr/bin/pmset -a disablesleep 0';

  it('turns the sleep off, then back on once released', async () => {
    const { sudo, mark, said, until } = setUp();
    const hold = startHold(mark, sudo);
    await until(1);
    assert.deepEqual([said(), existsSync(mark)], [[OFF], true]);
    hold.release();
    await hold.ended;
    assert.deepEqual([said(), existsSync(mark)], [[OFF, BACK], false]);
  });

  it('gives the sleep back when Atrium is killed', async () => {
    const { sudo, mark, said, until } = setUp();
    const code = `import { startHold } from ${JSON.stringify(new URL('./lid.ts', import.meta.url).href)}; startHold(${JSON.stringify(mark)}, ${JSON.stringify(sudo)}); setInterval(() => {}, 1000);`;
    const atrium = spawn(process.execPath, ['--input-type=module', '-e', code], { stdio: 'ignore' });
    await until(1);
    atrium.kill('SIGKILL');
    await until(2);
    assert.deepEqual(said(), [OFF, BACK]);
  });
});
