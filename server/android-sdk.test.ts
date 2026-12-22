import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { androidEnvironment, androidSupport, controlOf, findSdk } from './android-sdk.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'android-sdk-'));
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));
const write = (file: string, text = '') => { mkdirSync(path.dirname(file), { recursive: true }); writeFileSync(file, text); };

describe('the Android SDK of this computer', () => {
  it('is found where Android Studio puts it on each system, its programs under their own names', () => {
    const usual = { darwin: ['Library', 'Android', 'sdk'], linux: ['Android', 'Sdk'], win32: ['AppData', 'Local', 'Android', 'Sdk'] };
    for (const platform of ['darwin', 'linux', 'win32'] as const) {
      const home = path.join(base, platform), root = path.join(home, ...usual[platform]), exe = platform === 'win32' ? '.exe' : '';
      assert.equal(findSdk({}, platform, home), null, platform);
      write(path.join(root, 'platform-tools', `adb${exe}`));
      const sdk = findSdk({}, platform, home);
      assert.deepEqual([sdk?.root, sdk?.adb, androidSupport(sdk)], [root, path.join(root, 'platform-tools', `adb${exe}`), 'noEmulator'], platform);
      write(path.join(root, 'emulator', `emulator${exe}`));
      assert.equal(androidSupport(findSdk({}, platform, home)), 'ready', platform);
    }
  });

  it('gives its programs none of the user’s keys', () => {
    assert.deepEqual(androidEnvironment({ PATH: '/bin', GH_TOKEN: 'x', ANTHROPIC_API_KEY: 'x' }, null), { PATH: '/bin' });
  });

  it('reaches an emulator by the token it wrote, and not one that asks for more', () => {
    const home = path.join(base, 'running'), root = path.join(home, 'sdk'), folder = path.join(home, 'Library', 'Caches', 'TemporaryItems', 'avd', 'running');
    write(path.join(root, 'platform-tools', 'adb'));
    write(path.join(folder, 'pid_1.ini'), 'port.serial=5554\ngrpc.port=8554\n');
    write(path.join(folder, 'pid_2.ini'), 'port.serial=5556\ngrpc.port=8556\ngrpc.token=abc=\n');
    const sdk = findSdk({ ANDROID_HOME: root }, 'darwin', home)!;
    assert.deepEqual([controlOf(sdk, 'emulator-5554'), controlOf(sdk, 'emulator-5556')], [null, { port: 8556, token: 'abc=' }]);
  });
});
