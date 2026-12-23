import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { androidApps, appModules, builtApk, devClientLink, gradleCommand, gradleErrors, gradleTask, installAndroid, logcatLine, openAndroid, startsCodeOnAndroid } from './android-apps.ts';
import { findApps } from './ios-apps.ts';
import type { Ran } from './simulators.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'android-apps-'));
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));
let made = 0;
function folder(files: Record<string, string>) {
  const root = path.join(base, `p${++made}`);
  for (const [name, content] of Object.entries(files)) {
    mkdirSync(path.dirname(path.join(root, name)), { recursive: true });
    writeFileSync(path.join(root, name), content);
  }
  return root;
}
const said = (stdout: string, code = 0): Ran => ({ code, stdout: Buffer.from(stdout), stderr: '' });
const APP = 'plugins { id("com.android.application") version "9.0.0" }';

describe('the Android apps of a folder', () => {
  it('are its application modules, not its libraries nor what the top only names', () => {
    const root = folder({ 'settings.gradle.kts': '', 'build.gradle.kts': 'plugins { id("com.android.application") version "9.0.0" apply false\n alias(libs.plugins.android.application) apply false }', 'app/build.gradle.kts': APP, 'wear/build.gradle': "apply plugin: 'com.android.application'", 'kit/build.gradle.kts': 'plugins { id("com.android.library") }', 'zoo/build.gradle.kts': 'plugins { alias(libs.plugins.androidApplication) }' });
    assert.deepEqual(appModules(root), ['app', 'wear', 'zoo']);
    assert.deepEqual(findApps(root).map(({ kind, name, target }) => [kind, name, target]), [['gradle', path.basename(root), 'app'], ['gradle', 'wear', 'wear'], ['gradle', 'zoo', 'zoo']]);
    assert.deepEqual(appModules(folder({ 'app/build.gradle': APP })), [], 'no Gradle project');
  });

  it('are built by their own Gradle', () => {
    const root = folder({ gradlew: '', 'gradlew.bat': '' });
    assert.deepEqual(gradleCommand(root, 'app', 'Debug', 'arm64-v8a', 'linux'), ['/bin/sh', ['gradlew', ':app:assembleDebug', '--console=plain', '-PreactNativeArchitectures=arm64-v8a']]);
    assert.deepEqual(gradleCommand(root, '', 'Release', null, 'win32'), ['cmd.exe', ['/d', '/c', 'gradlew.bat', ':assembleRelease', '--console=plain']]);
    assert.equal(gradleCommand(folder({ a: '' }), 'app', 'Debug', null, 'linux'), null);
  });

  it('are found where Gradle put them, the newest of the version asked for', () => {
    const about = (variantName: string, outputFile: string, applicationId = 'com.exemple.bal_ades') => JSON.stringify({ applicationId, variantName, elements: [{ outputFile }] });
    const root = folder({ 'build/outputs/apk/free/debug/output-metadata.json': about('freeDebug', '../../x.apk'), 'build/outputs/apk/free/debug/x.apk': '', 'build/outputs/apk/release/output-metadata.json': about('release', 'r.apk'), 'build/outputs/apk/release/r.apk': '' });
    assert.deepEqual(builtApk(root, 'Debug'), { path: path.join(root, 'build/outputs/apk/free/debug/x.apk'), bundleId: 'com.exemple.bal_ades', executable: '' });
    const cut = (abi: string) => ({ outputFile: `${abi}.apk`, filters: [{ filterType: 'ABI', value: abi }] });
    const split = folder({ 'build/outputs/apk/debug/output-metadata.json': JSON.stringify({ applicationId: 'com.exemple', variantName: 'debug', elements: [cut('armeabi-v7a'), cut('arm64-v8a'), { outputFile: 'all.apk', filters: [] }] }), ...Object.fromEntries(['armeabi-v7a', 'arm64-v8a', 'all'].map((name) => [`build/outputs/apk/debug/${name}.apk`, ''])) });
    assert.deepEqual(['arm64-v8a', 'x86_64'].map((abi) => path.basename(builtApk(split, 'Debug', abi)!.path)), ['arm64-v8a.apk', 'all.apk']);
    assert.equal(builtApk(folder({ 'build/outputs/apk/debug/output-metadata.json': about('debug', 'a.apk', '-x; rm'), 'build/outputs/apk/debug/a.apk': '' }), 'Debug'), null);
  });
});

describe('what Android’s tools print', () => {
  it('says where a build is, and its errors at their place in the folder', () => {
    assert.equal(gradleTask('> Task :app:compileDebugKotlin'), 'app:compileDebugKotlin');
    assert.equal(gradleTask('> Task :app:x UP-TO-DATE'), null);
    const root = path.join(base, 'projet'), at = (name: string) => path.join(root, name);
    const output = [`e: file://${at('Main.kt')}:2:5 Unresolved reference 'ajouter'.`, `${at('Main.java')}:1: error: cannot find symbol`, `${at('Main.java')}:1: error: cannot find symbol`, `ERROR: ${at('res/a.xml')}:4: AAPT: error: attribute x not found.`, 'w: file:///x.kt:1:1 unused', '/ailleurs/B.java:9: error: no'].join('\n');
    const read = (file: string) => (file.endsWith('.kt') ? 'un\n  ajouter()\n' : 'code');
    assert.deepEqual(gradleErrors(output, [root], read).map(({ file, line, code }) => [file, line, code]), [['Main.kt', 2, 'ajouter()'], ['Main.java', 1, 'code'], [path.join('res', 'a.xml'), 4, ''], ['/ailleurs/B.java', 9, '']]);
  });

  it('says when an app’s JavaScript starts', () => {
    assert.equal(startsCodeOnAndroid('I/ReactNativeJS: Running "Nue" with {}'), true);
    for (const line of ['I/ReactNativeJS: prêt', 'I/Balades: Running "Nue" with {}', '']) assert.equal(startsCodeOnAndroid(line), false, line);
  });

  it('tells the app’s own lines from those of Android', () => {
    assert.deepEqual(logcatLine('W/Balades : sentier fermé', false), { level: 'warn', text: 'Balades: sentier fermé' });
    assert.equal(logcatLine('I/Choreographer: Skipped 30 frames!', false), null);
    assert.deepEqual(logcatLine('E/AndroidRuntime: java.lang.IllegalStateException: carte', true), { level: 'error', text: 'java.lang.IllegalStateException: carte' });
    assert.deepEqual(logcatLine('I/ReactNativeJS: prêt', true), { level: 'info', text: 'prêt' });
    assert.equal(logcatLine('E/unknown:ReactHost: \tat com.facebook.react.X', true), null, 'React Native’s own, whose tag holds a colon');
    assert.equal(logcatLine('I/ReactNativeJS: Running "Nue" with {}', true), null);
    assert.equal(logcatLine('D/Balades: bas', true), null, 'a JavaScript app speaks by its console');
    assert.equal(logcatLine('--------- beginning of main', false), null);
  });

  it('refuses an install and a screen that Android refused, though adb says all is well', async () => {
    await assert.rejects(installAndroid(async () => said('Performing Streamed Install\nFailure [INSTALL_FAILED_OLDER_SDK]'), '/a.apk'), /INSTALL_FAILED_OLDER_SDK/);
    await assert.rejects(openAndroid(async () => said('No activity found'), 'com.exemple'), /no screen/);
    const asked: string[] = [];
    await openAndroid(async (args) => { asked.push(args.join(' ')); return said('com.exemple/.Main$Alias'); }, 'com.exemple');
    assert.ok(asked[1].endsWith("-n 'com.exemple/.Main$Alias'"), 'whole for the device’s shell');
  });

  it('lists the user’s apps, then the few of Android worth opening', () => {
    const all = 'package:com.exemple.bal_ades versionCode:3\npackage:com.android.settings versionCode:36\npackage:com.android.shell versionCode:36\n';
    assert.deepEqual(androidApps('package:com.exemple.bal_ades versionCode:3\n', all, 'NAME\ncom.android.settings\n'), [
      { bundleId: 'com.exemple.bal_ades', name: 'bal_ades', version: '(3)', own: true, running: false }, { bundleId: 'com.android.settings', name: 'Settings', version: '(36)', own: false, running: true },
    ]);
  });

  it('sends Expo’s development client to the server of the code', () => {
    assert.equal(devClientLink(folder({ 'app/src/main/AndroidManifest.xml': '<data android:scheme="exp+carnet"/>' })), 'exp+carnet://expo-development-client/?url=http%3A%2F%2Flocalhost%3A8081');
    assert.equal(devClientLink(folder({ a: '' })), null);
  });
});
