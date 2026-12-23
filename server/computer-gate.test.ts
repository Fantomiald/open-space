import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { ComputerApp } from '../shared/computer.ts';
import { type ComputerAction, driverKeys, type GateContext, hasSecureField, judge, leavesTheApp, type Reading, userIsIn } from './computer-gate.ts';

const NOW = 100_000;
const app = (bundleId: string, name: string): ComputerApp => ({ bundleId, name });
const EDIT = app('com.apple.TextEdit', 'TextEdit');
const FIGMA = app('com.figma.Desktop', 'Figma');
const CHROME = app('com.google.Chrome', 'Google Chrome');
const TERMINAL = app('com.apple.Terminal', 'Terminal');

const reading = (over: Partial<Reading> = {}): Reading => ({ at: NOW - 100, front: { pid: 10, ...FIGMA }, windows: [], secure: false, idleMs: 60_000, ...over });

const click: ComputerAction = { kind: 'click' };
const type: ComputerAction = { kind: 'type' };
const press = (...keys: string[]): ComputerAction => ({ kind: 'press', keys });
const ALL_ACTIONS: ComputerAction[] = [{ kind: 'open', app: EDIT }, { kind: 'look' }, click, type, { kind: 'set' }, press('Return'), { kind: 'scroll' }];

const context = (over: Partial<GateContext> = {}): GateContext => ({ now: NOW, planMode: false, showsAtrium: false, cardWaiting: false, ...over });
const verdictIn = (used: ComputerApp | null, action: ComputerAction, { on = reading(), agreed = [EDIT.bundleId], ...over }: Partial<GateContext> & { on?: Reading | null; agreed?: string[] } = {}) =>
  judge(on, used, action, new Set(agreed), context(over));
const verdict = (action: ComputerAction, over: Parameters<typeof verdictIn>[2] = {}) => verdictIn(EDIT, action, over);

const ALLOW = { do: 'allow' };
const refuse = (why: string) => ({ do: 'refuse', why });
const ask = (of: ComputerApp, once: boolean, reason: string) => ({ do: 'ask', app: { bundleId: of.bundleId, name: of.name }, once, reason });

describe('the app the agent uses', () => {
  it('lets every action through once agreed, whatever the user has in front', () => {
    for (const front of [FIGMA, EDIT, TERMINAL, app('com.apple.Spotlight', 'Spotlight')]) {
      for (const action of ALL_ACTIONS) assert.deepEqual(verdict(action, { on: reading({ front: { pid: 1, ...front } }) }), ALLOW, `${front.name} ${action.kind}`);
    }
  });

  it('asks for an app not agreed yet, before every action', () => {
    for (const action of ALL_ACTIONS) assert.deepEqual(verdict(action, { agreed: [] }), ask(EDIT, false, 'new'), action.kind);
    assert.deepEqual(verdict({ kind: 'open', app: FIGMA }), ask(FIGMA, false, 'new'));
  });

  it('refuses to act before an app was opened, or in one it cannot name', () => {
    assert.deepEqual(verdictIn(null, type), refuse('noApp'));
    assert.deepEqual(verdictIn(null, { kind: 'look' }), refuse('noApp'));
    assert.deepEqual(verdict({ kind: 'open', app: app('', 'Mystery') }), refuse('noApp'));
  });

  it('says what the Finder can do, and asks for it once', () => {
    const finder = app('com.apple.finder', 'Finder');
    assert.deepEqual(verdictIn(finder, click), ask(finder, false, 'files'));
    assert.deepEqual(verdictIn(finder, click, { agreed: [finder.bundleId] }), ALLOW);
  });
});

describe('apps that ask at each action, agreed or not', () => {
  const each: [string, ComputerApp[]][] = [
    ['passwords', ['com.apple.keychainaccess', 'com.apple.Passwords', 'com.apple.Passwords.MenuBarExtra', 'com.1password.1password', 'com.agilebits.onepassword7', 'com.bitwarden.desktop', 'com.dashlane.dashlanephonefinal', 'com.lastpass.LastPass', 'org.keepassxc.keepassxc', 'me.proton.pass.electron', 'in.sinew.Enpass-Desktop', 'com.nordpass.macos', 'com.markmcguill.strongbox.mac', 'com.keepersecurity.passwordmanager', 'com.hicknhacksoftware.MacPass'].map((id) => app(id, id))],
    ['system', ['com.apple.systempreferences'].map((id) => app(id, id))],
    ['terminal', ['com.apple.Terminal', 'com.googlecode.iterm2', 'net.kovidgoyal.kitty', 'org.alacritty', 'io.alacritty', 'com.github.wez.wezterm', 'dev.warp.Warp-Stable', 'com.mitchellh.ghostty', 'co.zeit.hyper', 'org.tabby', 'com.raphaelamorim.rio', 'dev.commandline.waveterm', 'com.termius-dmg.mac'].map((id) => app(id, id))],
    ['code', ['com.microsoft.VSCode', 'com.microsoft.VSCodeInsiders', 'com.todesktop.230313mzl4w4u92', 'dev.zed.Zed', 'com.apple.dt.Xcode', 'com.jetbrains.WebStorm'].map((id) => app(id, id))],
    ['automation', ['com.apple.ScriptEditor2', 'com.apple.Automator', 'com.apple.shortcuts', 'com.raycast.macos', 'com.runningwithcrayons.Alfred'].map((id) => app(id, id))],
    ['atrium', ['io.github.fantomiald.open-space', 'com.github.Electron'].map((id) => app(id, id))],
  ];

  for (const [reason, apps] of each) {
    it(`${reason}: a card at each action, for this action only`, () => {
      for (const used of apps) {
        const actions: ComputerAction[] = [click, type, press('Return'), { kind: 'look' }, { kind: 'open', app: used }];
        for (const action of actions) {
          assert.deepEqual(verdictIn(used, action, { agreed: [used.bundleId] }), ask(used, true, reason), `${used.name} ${action.kind}`);
        }
      }
    });
  }

  it('lets the one action the user allowed through, and nothing else', () => {
    assert.deepEqual(verdictIn(TERMINAL, type, { allowedOnce: TERMINAL }), ALLOW);
    assert.deepEqual(verdictIn(TERMINAL, press('cmd+tab'), { allowedOnce: TERMINAL }), refuse('shortcut'));
    const settings = app('com.apple.systempreferences', 'System Settings');
    assert.deepEqual(verdictIn(settings, type, { allowedOnce: TERMINAL }), ask(settings, true, 'system'));
  });

  it('takes a window that shows Atrium for Atrium, but to open another app', () => {
    assert.deepEqual(verdictIn(CHROME, click, { agreed: [CHROME.bundleId] }), ALLOW);
    assert.deepEqual(verdictIn(CHROME, click, { agreed: [CHROME.bundleId], showsAtrium: true }), ask(CHROME, true, 'atrium'));
    assert.deepEqual(verdictIn(CHROME, { kind: 'open', app: EDIT }, { showsAtrium: true }), ALLOW);
  });
});

describe('what is never done, even asked', () => {
  const system: [string, string][] = [
    ['com.apple.SecurityAgent', 'SecurityAgent'], ['com.apple.UserNotificationCenter', 'UserNotificationCenter'],
    ['com.apple.LocalAuthentication.UIAgent', 'coreautha'], ['com.apple.loginwindow', 'loginwindow'], ['com.apple.Spotlight', 'Spotlight'],
    ['com.apple.accessibility.universalAccessAuthWarn', 'universalAccessAuthWarn'], ['com.apple.coreservices.uiagent', 'CoreServicesUIAgent'],
  ];

  it('refuses to use or open one of macOS’s security programs or Spotlight', () => {
    for (const [bundleId, name] of system) {
      const forbidden = app(bundleId, name);
      assert.deepEqual(verdictIn(forbidden, type, { allowedOnce: forbidden }), refuse('systemWindow'), name);
      assert.deepEqual(verdict({ kind: 'open', app: forbidden }, { allowedOnce: forbidden }), refuse('systemWindow'), name);
    }
  });
});

describe('in doubt', () => {
  const every = (over: Parameters<typeof verdictIn>[2]) => ALL_ACTIONS.map((action) => verdict(action, over));
  const all = (why: string) => ALL_ACTIONS.map(() => refuse(why));

  it('refuses on a reading of 500 ms or more, from the future, or none', () => {
    assert.deepEqual(verdict(type, { on: reading({ at: NOW - 499 }) }), ALLOW);
    for (const at of [NOW - 500, NOW + 1000, Number.NaN]) assert.deepEqual(every({ on: reading({ at }) }), all('stale'));
    assert.deepEqual(every({ on: null }), all('stale'));
  });

  it('refuses every action while a card waits, the user’s Allow included', () => {
    assert.deepEqual(every({ cardWaiting: true, allowedOnce: EDIT }), all('cardWaiting'));
  });

  it('only looks in plan mode', () => {
    for (const action of ALL_ACTIONS) assert.deepEqual(verdict(action, { planMode: true }), action.kind === 'look' ? ALLOW : refuse('planMode'), action.kind);
  });

  it('does nothing in the app where the user types a password, and is not stopped by one typed elsewhere', () => {
    const inApp = ALL_ACTIONS.filter((each) => each.kind !== 'open');
    for (const action of inApp) {
      assert.deepEqual(verdict(action, { on: reading({ secure: true, front: { pid: 1, ...EDIT } }) }), refuse('password'), action.kind);
      assert.deepEqual(verdict(action, { on: reading({ secure: true, front: null }) }), refuse('password'), action.kind);
      assert.deepEqual(verdict(action, { on: reading({ secure: true }) }), ALLOW, action.kind);
    }
  });
});

describe('the user in the same app', () => {
  it('is there while they touch the mouse or the keyboard with it in front', () => {
    const front = { pid: 1, ...EDIT };
    assert.equal(userIsIn(reading({ front, idleMs: 100 }), EDIT), true);
    assert.equal(userIsIn(reading({ front, idleMs: 2000 }), EDIT), false);
    assert.equal(userIsIn(reading({ idleMs: 100 }), EDIT), false);
    assert.equal(userIsIn(null, EDIT), false);
    assert.equal(userIsIn(reading({ front, idleMs: 100 }), null), false);
  });
});

describe('shortcuts that leave the app', () => {
  const forbidden = [
    'cmd+tab', 'cmd+shift+tab', 'Tab+cmd', 'COMMAND+TAB', 'shift+Command+Tab',
    'cmd+space', 'alt+cmd+space', 'option+space', 'ctrl+spacebar', 'control+cmd+space',
    'ctrl+up', 'ctrl+down', 'ctrl+left', 'Ctrl+Right', 'control+arrow_up', 'ctrl+shift+left',
    'cmd+alt+escape', 'option+command+esc', 'shift+alt+cmd+esc',
    'cmd+q', 'ctrl+cmd+q', 'cmd+control+Q', 'cmd+shift+q', 'alt+shift+cmd+q', 'cmd+h', 'H+cmd', 'alt+command+h',
    'cmd+shift+3', 'shift+cmd+4', '5+cmd+shift', 'cmd+ctrl+shift+4', 'command+shift+6',
    'f3', 'f11', 'ctrl+f2', 'ctrl+f3', 'ctrl+f8', 'fn+a', 'fn+left',
  ];

  it('are refused in any order and case', () => {
    for (const chord of forbidden) {
      // 'Tab+cmd' and '5+cmd+shift' are not chords the driver reads: refused all the same
      assert.equal(leavesTheApp([chord]), true, chord);
      assert.deepEqual(verdict(press(chord)), refuse('shortcut'), chord);
    }
  });

  it('go one at a time: a longer list is refused, each chord being judged on a reading of its own', () => {
    for (const keys of [['cmd+a', 'cmd+c'], ['ctrl+tab', 'Return'], ['tab', 'a'], ['w', 'h', 'o', 'Return']]) {
      assert.deepEqual(verdict(press(...keys)), refuse('sequence'), keys.join(' '));
    }
    assert.deepEqual(verdict(press('cmd+a', 'cmd+tab')), refuse('shortcut'));
  });

  it('are found anywhere in a sequence', () => {
    assert.equal(leavesTheApp(['cmd+a', 'cmd+c', 'cmd+tab']), true);
  });

  it('include whatever cannot be read as a chord', () => {
    for (const chord of ['', ' ', 'cmd+', '+a', 'super+a', 'meta+tab', '⌘+tab', 'cmd,tab', 'cmd tab', 'cmd+cmd+a', 'cmd+command+a', 'mission_control', 'constructor', 'toString+a']) {
      assert.equal(leavesTheApp([chord]), true, JSON.stringify(chord));
    }
    assert.equal(leavesTheApp([]), true);
    assert.equal(leavesTheApp([3] as unknown as string[]), true);
    assert.equal(leavesTheApp('cmd+a' as unknown as string[]), true);
  });

  it('leave the ordinary ones alone', () => {
    const ordinary = ['Return', 'enter', 'Tab', 'shift+tab', 'escape', 'space', 'shift+space', 'up', 'alt+left', 'cmd+left', 'cmd+a', 'cmd+c', 'cmd+v', 'cmd+s', 'cmd+z', 'cmd+shift+z', 'h', 'q', 'ctrl+h', 'cmd+w', 'cmd+`', 'cmd+3', 'cmd+shift+t', 'ctrl+a', 'f5', 'delete', 'backspace', 'forward_delete', 'cmd+[', 'cmd+=', 'page_down', ' cmd + b '];
    for (const chord of ordinary) assert.equal(leavesTheApp([chord]), false, chord);
    assert.equal(leavesTheApp(ordinary), false);
  });
});

describe('driverKeys', () => {
  it('names the modifiers and the key as the driver does', () => {
    for (const [chord, keys] of [['cmd+s', ['cmd', 's']], ['Command + Shift+T', ['cmd', 'shift', 't']], ['option+left', ['alt', 'left']], ['cmd+comma', ['cmd', ',']], ['cmd+[', ['cmd', '[']], ['Enter', ['return']], ['esc', ['escape']]] as const) {
      assert.deepEqual(driverKeys(chord), keys, chord);
    }
  });
});

describe('hasSecureField', () => {
  it('finds a password field by its role, and says yes without a list', () => {
    const plain = { role: 'AXTextField', subrole: '' };
    assert.equal(hasSecureField([plain, { role: 'AXTextField', subrole: 'AXSecureTextField' }]), true);
    assert.equal(hasSecureField([{ role: 'AXSecureTextField', subrole: '' }]), true);
    assert.equal(hasSecureField([plain]), false);
    assert.equal(hasSecureField([]), false);
    assert.equal(hasSecureField(null), true);
  });
});
