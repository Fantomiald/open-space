import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { appTargets, findApps, usesSwiftPackages, xcodeArguments } from './ios-apps.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'ios-apps-'));
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));
let made = 0;
function folder(files: Record<string, string>) {
  const root = path.join(base, String(++made));
  for (const [name, content] of Object.entries(files)) {
    mkdirSync(path.dirname(path.join(root, name)), { recursive: true });
    writeFileSync(path.join(root, name), content);
  }
  return root;
}
const target = (name: string, type = 'application') => `isa = PBXNativeTarget;\n name = ${name};\n productType = "com.apple.product-type.${type}";\n`;
const EXPO = '{"dependencies":{"expo":"^57.0.0"}}';

describe('the apps of a folder', () => {
  it('keeps the app targets of a project only', () => {
    assert.deepEqual(appTargets(`SDKROOT = iphoneos;${target('Randos')}${target('Widget', 'app-extension')}${target('"Randos admin"')}${target('Tests', 'bundle.unit-test')}`), ['Randos', 'Randos admin']);
    assert.deepEqual(appTargets(`SDKROOT = macosx;${target('Mac')}`), []);
  });

  it('finds an Expo app once, with or without its iOS project, and the others of a monorepo', () => {
    const root = folder({
      'package.json': EXPO, 'apps/carnet/package.json': EXPO, 'apps/carnet/app.json': '{"expo":{"name":"Carnet"}}', 'apps/carnet/ios/Carnet.xcodeproj/project.pbxproj': target('Carnet'),
      'admin/Admin.xcodeproj/project.pbxproj': target('Admin'), 'node_modules/x/X.xcodeproj/project.pbxproj': target('X'),
    });
    assert.deepEqual(findApps(root).map(({ name, kind }) => [name, kind]), [['Admin', 'xcode'], ['Carnet', 'expo']]);
    assert.equal(new Set(findApps(root).map((app) => app.id)).size, 2);
    assert.equal(findApps(folder({ 'package.json': EXPO, 'app.config.ts': '' }))[0].target, '');
  });

  it('opens the workspace of CocoaPods rather than the project', () => {
    assert.deepEqual(xcodeArguments(folder({ 'A.xcodeproj/project.pbxproj': '', 'A.xcworkspace/x': '' }))?.[0], '-workspace');
    assert.deepEqual(xcodeArguments(folder({ 'A.xcodeproj/project.pbxproj': '' }))?.[0], '-project');
    assert.equal(xcodeArguments(folder({ 'readme.md': '' })), null);
  });

  it('never follows a link', { skip: process.platform === 'win32', timeout: 5000 }, () => {
    const root = folder({ 'app.json': '{"expo":{}}' });
    symlinkSync('/dev/zero', path.join(root, 'package.json'));
    assert.deepEqual(findApps(root), []);
  });
});

describe('a React Native app without CocoaPods', () => {
  const manifest = '{"dependencies":{"react-native":"0.89.1"}}';
  const packages = `${target('Nue')} A7 /* x */ = {isa = XCLocalSwiftPackageReference; relativePath = build/generated/autolinking;};`;

  it('is one with its Xcode project alone, and says its libraries are Swift packages', () => {
    const root = folder({ 'package.json': manifest, 'app.json': '{"displayName":"Nue"}', 'ios/Nue.xcodeproj/project.pbxproj': packages });
    assert.deepEqual(findApps(root).map(({ kind, name }) => [kind, name]), [['react-native', 'Nue']]);
    assert.equal(usesSwiftPackages(path.join(root, 'ios')), true);
    const saved = folder({ 'Nue.xcodeproj/project.pbxproj': packages.replace('; relativePath', ';\n\t\t\trelativePath'), 'Nue.xcworkspace/contents.xcworkspacedata': '' });
    assert.equal(usesSwiftPackages(saved), true, 'as Xcode writes it');
    assert.equal(xcodeArguments(saved)?.[0], '-project', 'not the workspace CocoaPods left');
  });

  it('still takes CocoaPods where the project does not list them, one of the user’s own included', () => {
    const own = `${target('App')} B1 = {isa = XCLocalSwiftPackageReference; relativePath = ../Kit;};`;
    assert.equal(usesSwiftPackages(folder({ 'Podfile': '', 'App.xcodeproj/project.pbxproj': own })), false);
    assert.equal(usesSwiftPackages(folder({ 'Podfile': '' })), false);
  });
});
