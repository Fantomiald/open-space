import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { IosProjects, SessionPlaces, isIosProject } from './ios-projects.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'ios-'));
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));
let made = 0;
function folder(files: Record<string, string>) {
  const root = path.join(base, String(++made));
  mkdirSync(root);
  for (const [name, content] of Object.entries(files)) {
    mkdirSync(path.dirname(path.join(root, name)), { recursive: true });
    writeFileSync(path.join(root, name), content);
  }
  return root;
}

describe('the folders with an iOS app', () => {
  it('knows an Xcode project, a Podfile and an Expo app, a few folders down too', () => {
    const projects: Record<string, string>[] = [{ 'App.xcodeproj/project.pbxproj': '' }, { 'ios/Podfile': '' }, { 'app/build.gradle.kts': 'plugins { id("com.android.application") }' }, { 'package.json': '{"dependencies":{"expo":"^57.0.0"}}' }, { 'apps/mobile/ios/App.xcworkspace/x': '' }];
    for (const files of projects) {
      assert.equal(isIosProject(folder(files)), true, Object.keys(files)[0]);
    }
  });

  it('leaves the others, and what the dependencies hold', () => {
    assert.equal(isIosProject(folder({ 'package.json': '{"dependencies":{"react":"19"}}', 'src/index.ts': '' })), false);
    assert.equal(isIosProject(folder({ 'node_modules/lib/ios/Podfile': '', '.cache/Podfile': '' })), false);
    assert.equal(isIosProject(path.join(base, 'missing')), false);
  });

  it('takes neither an Angular nor a Nuxt app for one, nor the home folder', () => {
    assert.equal(isIosProject(folder({ 'src/app/app.config.ts': '' })), false);
    assert.equal(isIosProject(folder({ 'app.config.ts': '' })), false);
    assert.equal(isIosProject(os.homedir()), false);
  });

  it('never follows a link, which could lead to an endless file', { skip: process.platform === 'win32', timeout: 5000 }, () => {
    const root = folder({ 'src/index.ts': '' });
    for (const name of ['package.json', 'app.json', 'Podfile']) symlinkSync('/dev/zero', path.join(root, name));
    assert.equal(isIosProject(root), false);
  });

  it('gives up on a huge tree', () => {
    const files = Object.fromEntries(Array.from({ length: 220 }, (_, at) => [`d${String(at).padStart(3, '0')}/file`, '']));
    assert.equal(isIosProject(folder({ ...files, 'z/App.xcodeproj/x': '' })), false);
  });

  it('looks at a folder once a minute at most, and no more once it is one', () => {
    let now = 0, looks = 0, ios = false;
    const projects = new IosProjects(() => { looks++; return ios; }, () => now);
    assert.deepEqual(projects.among(['/a', '/a']), []);
    ios = true;
    assert.deepEqual([projects.has('/a'), looks], [false, 1]);
    now = 61_000;
    assert.deepEqual(projects.among(['/a']), ['/a']);
    now = 200_000;
    assert.deepEqual([projects.has('/a'), looks], [true, 2]);
  });
});

it('looks at the folders again when a session comes, moves or ends, and once a minute, not at each of its messages', () => {
  let now = 0;
  const places = new SessionPlaces(() => now);
  assert.deepEqual([places.moved('s1', '/a'), places.moved('s1', '/a'), places.moved('s2', '/a'), places.moved('s1', '/b'), places.moved('s1', null)], [true, false, true, true, true]);
  assert.equal(places.moved('s1', null), false);
  now += 60_000;
  assert.deepEqual([places.moved('s2', '/a'), places.moved('s1', null)], [true, false]);
  places.forget('s2');
  assert.equal(places.moved('s2', '/a'), true);
});
