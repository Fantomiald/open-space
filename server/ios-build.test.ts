import assert from 'node:assert/strict';
import path from 'node:path';
import { describe, it } from 'node:test';
import { pathToFileURL } from 'node:url';
import { buildErrors, builtApp, compiledFile, installedApps, logPredicate, metroLine, printedLine, runningApps, schemeFor, schemesOf, startsCode, systemLine } from './ios-build.ts';

describe('what xcodebuild prints', () => {
  it('names the file being compiled, and nothing for its other lines', () => {
    assert.equal(compiledFile('SwiftCompile normal arm64 Compiling\\ RandoDetail.swift,\\ RandoList.swift /tmp/a.swift (in target)'), 'RandoDetail.swift');
    assert.equal(compiledFile('SwiftCompile normal arm64 Compiling\\ Ma\\ Liste.swift /tmp/a.swift'), 'Ma Liste.swift');
    assert.equal(compiledFile('CompileC /b/o.o /src/Pods/RCT\\ View.mm normal arm64 objective-c++ com.apple'), 'RCT View.mm');
    for (const line of ['', 'Ld /b/App normal', 'SwiftCompile normal arm64 /tmp/a.swift']) assert.equal(compiledFile(line), null, line);
  });

  it('tells each error once, with its line as an editor counts it, its code, and a path from the folder', () => {
    const file = path.resolve('/work/randos/Randos/App.swift');
    const error = { message: "Cannot find 'manquant' in scope", sourceURL: `${pathToFileURL(file)}#StartingLineNumber=1&StartingColumnNumber=4` };
    const errors = buildErrors(JSON.stringify({ errors: [error, error, { message: 'No profile' }] }), [path.resolve('/work/randos')], (asked) => (asked === file ? 'import SwiftUI\n  Text(manquant)\n' : null));
    assert.deepEqual(errors, [
      { file: path.join('Randos', 'App.swift'), line: 2, message: "Cannot find 'manquant' in scope", code: 'Text(manquant)' },
      { file: '', line: 0, message: 'No profile', code: '' },
    ]);
  });

  it('finds the app built, and the scheme that builds a target among a hundred libraries', () => {
    const settings = (target: string, type: string) => ({ target, buildSettings: { PRODUCT_TYPE: type, TARGET_BUILD_DIR: '/b', FULL_PRODUCT_NAME: `${target}.app`, PRODUCT_BUNDLE_IDENTIFIER: `com.exemple.${target}`, EXECUTABLE_NAME: target } });
    const json = JSON.stringify([settings('Lib', 'com.apple.product-type.framework'), settings('Autre', 'com.apple.product-type.application'), settings('Randos', 'com.apple.product-type.application')]);
    assert.deepEqual(builtApp(json, 'Randos'), { path: path.join('/b', 'Randos.app'), bundleId: 'com.exemple.Randos', executable: 'Randos' });
    assert.equal(builtApp('[]', 'Randos'), null);
    assert.deepEqual(schemesOf('{"workspace":{"schemes":["A","B"]}}'), ['A', 'B']);
    assert.equal(schemeFor('Randos', ['EXApp', 'Randos (Dev)', 'Randos']), 'Randos');
    assert.equal(schemeFor('Randos', ['EXApp', 'Randos (Dev)']), 'Randos (Dev)');
    assert.equal(schemeFor('Randos', ['Prod']), 'Prod');
    assert.equal(schemeFor('Randos', ['EXApp', 'EXCore']), null);
  });
});

describe('the log of an app', () => {
  it('reads what it prints, without the date of an NSLog nor the line of simctl', () => {
    assert.deepEqual(printedLine('2026-12-22 14:40:55.567 Randos[98219:117519097] liste affichée\r'), { level: 'info', text: 'liste affichée' });
    assert.equal(printedLine('Randos/App.swift:15: Fatal error: rando introuvable')?.level, 'error');
    for (const line of ['com.exemple.randos: 98219', '  ']) assert.equal(printedLine(line), null, line);
  });

  it('reads Metro’s console and the code it cannot read, not its progress', () => {
    assert.deepEqual(metroLine(' \u001b[33mWARN\u001b[39m  image absente'), { level: 'warn', text: 'image absente' });
    assert.deepEqual(metroLine(' ERROR  montee manquante '), { level: 'error', text: 'montee manquante' });
    assert.deepEqual(metroLine('iOS Bundling failed 41ms index.js'), { level: 'error', text: 'iOS Bundling failed 41ms index.js', broken: true });
    for (const line of ['iOS Bundled 812ms index.js (620 modules)', 'Starting Metro Bundler', ' LOG  ']) assert.equal(metroLine(line), null, line);
  });

  it('reads the system’s log', () => {
    assert.deepEqual(systemLine('{"eventMessage":"rando absente","messageType":"Error","subsystem":"com.exemple"}'), { level: 'error', text: 'rando absente' });
    assert.equal(systemLine('{"eventMessage":"prête","messageType":"Default"}')?.level, 'info');
    assert.equal(systemLine('{"eventMessage":"Running \\"main\\" with {}","subsystem":"com.facebook.react.log"}'), null);
    assert.equal(systemLine('Filtering the log data using "process == x"'), null);
  });

  it('knows when the code of an app starts, from React Native alone', () => {
    assert.equal(startsCode('{"eventMessage":"Running \\"main\\" with {}","subsystem":"com.facebook.react.log"}'), true);
    assert.equal(startsCode('{"eventMessage":"Running \\"main\\" with {}","subsystem":"com.exemple"}'), false);
    for (const line of ['{"eventMessage":"prête","subsystem":"com.facebook.react.log"}', 'Filtering the log data', '']) assert.equal(startsCode(line), false, line);
  });

  it('never lets the name of a program out of its quotes', () => {
    assert.ok(logPredicate('A" OR process != "B', false).startsWith('process == "A OR process != B" AND '));
  });
});

it('lists the user’s apps first, then a few of iOS, those open told', () => {
  const app = (CFBundleIdentifier: string, ApplicationType: string, CFBundleDisplayName = '') => ({ CFBundleIdentifier, ApplicationType, CFBundleDisplayName, CFBundleShortVersionString: '1.4', CFBundleVersion: '52' });
  const json = JSON.stringify({ a: app('com.apple.Maps', 'System', 'Plans'), b: app('com.apple.Hidden', 'System'), c: app('com.exemple.randos', 'User', 'Randos') });
  const open = runningApps('123\t0\tUIKitApplication:com.exemple.randos[c1d2][rb-legacy]\n-\t0\tcom.apple.other');
  assert.deepEqual(installedApps(json, open), [
    { bundleId: 'com.exemple.randos', name: 'Randos', version: '1.4 (52)', own: true, running: true },
    { bundleId: 'com.apple.Maps', name: 'Plans', version: '1.4 (52)', own: false, running: false },
  ]);
});
