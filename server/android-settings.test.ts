import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { androidAnswers, readAndroid, setAndroid, shellWord } from './android-settings.ts';
import type { Ran } from './simulators.ts';

const said = (stdout = '', code = 0): Ran => ({ code, stdout: Buffer.from(stdout), stderr: '' });
const DUMP = `android.permission.CAMERA: granted=false, flags=[ USER_SET|USER_SENSITIVE_WHEN_DENIED]
 android.permission.ACCESS_FINE_LOCATION: granted=true, flags=[ X]
 android.permission.POST_NOTIFICATIONS: granted=false, flags=[ X]
 android.permission.INTERNET: granted=true`;

function device(answer: (asked: string) => Ran = () => said()) {
  const asked: string[] = [];
  return { asked, adb: async (args: readonly string[]) => { const line = args.join(' '); asked.push(line); return answer(line); } };
}

describe('the settings of an Android emulator', () => {
  it('are read from the device, with only the permissions the app asks for', async () => {
    assert.deepEqual(androidAnswers(DUMP), { camera: 'denied', notifications: 'ask', location: 'granted' });
    const { adb } = device((line) => said(line.includes('uimode') ? 'Night mode: yes' : line.includes('font_scale') ? '1.3' : line.includes('contrast') ? 'null' : DUMP));
    const { appearance, contrast, textSize, place, permissions } = await readAndroid(adb, 'com.exemple', '1,2');
    assert.deepEqual([appearance, contrast, textSize, place, permissions?.location], ['dark', false, 'extra-extra-large', '1,2', 'granted']);
  });

  it('keep what the user or the app wrote in one word for the device’s shell', async () => {
    const { adb, asked } = device();
    await setAndroid(adb, { kind: 'open', url: "app://x';reboot;'" }, () => null);
    assert.equal(asked[0], "shell am start -W -a android.intent.action.VIEW -d 'app://x'\\'';reboot;'\\'''");
    assert.equal(shellWord('$(id)'), "'$(id)'");
    await assert.rejects(setAndroid(adb, { kind: 'open', url: 'file:///data/x' }, () => null), /cannot be opened/);
    await setAndroid(adb, { kind: 'place', place: '48.8,2.3' }, () => null);
    assert.equal(asked.at(-1), 'emu geo fix 2.3 48.8', 'the longitude first');
  });

  it('say what Android refused, though adb says all is well', async () => {
    await assert.rejects(setAndroid(device(() => said('Error: Activity not started, unable to resolve Intent')).adb, { kind: 'open', url: 'rien://x' }, () => null), /unable to resolve/);
    await assert.rejects(setAndroid(device(() => said('java.lang.SecurityException: not requested')).adb, { kind: 'permission', bundleId: 'com.exemple', permission: 'camera', answer: 'granted' }, () => null), /SecurityException/);
    await assert.rejects(setAndroid(device().adb, { kind: 'permission', bundleId: 'com.exemple', permission: 'reminders', answer: 'granted' }, () => null), /no such permission/);
    await assert.rejects(setAndroid(device().adb, { kind: 'notify', bundleId: 'com.exemple', payload: '{}' }, () => null), /no notification/);
  });
});
