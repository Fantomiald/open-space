import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { ComputerApp } from '../shared/computer.ts';
import { type ComputerAction, type GateContext, hasSecureField, judge, leavesTheApp, ownerAt, type Reading, type ScreenWindow, takenBack } from './computer-gate.ts';

const NOW = 100_000;
const app = (bundleId: string, name: string): ComputerApp => ({ bundleId, name });
const EDIT = app('com.apple.TextEdit', 'TextEdit');
const FIGMA = app('com.figma.Desktop', 'Figma');

const windowOf = (of: ComputerApp, pid: number, over: Partial<ScreenWindow> = {}): ScreenWindow =>
  ({ id: pid, pid, bundleId: of.bundleId, owner: of.name, layer: 0, bounds: { x: 100, y: 100, width: 600, height: 400 }, ...over });
/** the Dock covers the whole screen with a window nobody sees, on top of everything */
const OVERLAY = windowOf(app('com.apple.dock', 'Dock'), 2, { layer: 20, bounds: { x: 0, y: 0, width: 1800, height: 1169 } });

/** `front` in front with one window, under the Dock's overlay */
const reading = (front: ComputerApp = EDIT, over: Partial<Reading> = {}): Reading => ({
  at: NOW - 100,
  pointer: { x: 0, y: 0 },
  front: { pid: 10, ...front },
  windows: [OVERLAY, windowOf(front, 10)],
  usable: [{ x: 0, y: 39, width: 1800, height: 1050 }],
  secure: false,
  ...over,
});

const INSIDE = { x: 300, y: 300 };
const click: ComputerAction = { kind: 'click', at: INSIDE };
const type: ComputerAction = { kind: 'type' };
const press = (...keys: string[]): ComputerAction => ({ kind: 'press', keys });
const ALL_ACTIONS: ComputerAction[] = [{ kind: 'open', app: EDIT }, { kind: 'look' }, click, type, press('Return'), { kind: 'scroll', at: INSIDE }];

const context = (over: Partial<GateContext> = {}): GateContext => ({ now: NOW, planMode: false, atriumInFront: false, atriumShown: false, cardWaiting: false, ...over });
const AGREED = new Set([EDIT.bundleId]);
const verdict = (action: ComputerAction, on: Reading | null = reading(), over: Partial<GateContext> = {}, agreed: ReadonlySet<string> = AGREED) =>
  judge(on, action, agreed, context(over));

const ALLOW = { do: 'allow' };
const refuse = (why: string) => ({ do: 'refuse', why });
const ask = (of: ComputerApp, once: boolean, reason: string) => ({ do: 'ask', app: { bundleId: of.bundleId, name: of.name }, once, reason });

describe('the agreed app in front', () => {
  it('lets every action through', () => {
    for (const action of ALL_ACTIONS) assert.deepEqual(verdict(action), ALLOW, action.kind);
  });

  it('asks for an app not agreed yet, before every action', () => {
    for (const action of ALL_ACTIONS) assert.deepEqual(verdict(action, reading(), {}, new Set()), ask(EDIT, false, 'new'), action.kind);
  });

  it('asks for another app that came in front, even with the agreed window under the point', () => {
    const on = reading(FIGMA, { windows: [OVERLAY, windowOf(EDIT, 11), windowOf(FIGMA, 10)] });
    assert.deepEqual(verdict(click, on), ask(FIGMA, false, 'new'));
    assert.deepEqual(verdict(type, reading(FIGMA)), ask(FIGMA, false, 'new'));
  });

  it('opens an agreed app whatever is in front, and asks for one not agreed', () => {
    assert.deepEqual(verdict({ kind: 'open', app: EDIT }, reading(FIGMA)), ALLOW);
    assert.deepEqual(verdict({ kind: 'open', app: FIGMA }), ask(FIGMA, false, 'new'));
  });

  it('refuses to open an app it cannot name', () => {
    assert.deepEqual(verdict({ kind: 'open', app: app('', 'Mystery') }), refuse('noApp'));
  });
});

describe('the point of a click or a scroll', () => {
  const covered = (by: ComputerApp) => reading(EDIT, { windows: [OVERLAY, windowOf(by, 11, { layer: 3, bounds: { x: 250, y: 250, width: 100, height: 100 } }), windowOf(EDIT, 10)] });

  it('asks for the app whose window covers it, while the agreed app stays in front', () => {
    for (const action of [click, { kind: 'scroll', at: INSIDE }] as ComputerAction[]) assert.deepEqual(verdict(action, covered(FIGMA)), ask(FIGMA, false, 'new'), action.kind);
  });

  it('refuses when agreeing would not help: the app above is agreed, or asks at each action', () => {
    assert.deepEqual(verdict(click, covered(FIGMA), {}, new Set([EDIT.bundleId, FIGMA.bundleId])), refuse('covered'));
    assert.deepEqual(verdict(click, covered(app('io.github.fantomiald.open-space', 'Atrium'))), refuse('covered'));
    assert.deepEqual(verdict(click, covered(app('', 'Overlay'))), refuse('covered'));
  });

  it('allows a second window of the app in front', () => {
    assert.deepEqual(verdict(click, reading(EDIT, { windows: [OVERLAY, windowOf(EDIT, 10, { layer: 101 }), windowOf(EDIT, 10)] })), ALLOW);
  });

  it('tells two apps without a bundle id apart by their process', () => {
    const bare = app('', 'Tool');
    const on = reading(bare, { windows: [windowOf(app('', 'Other'), 11), windowOf(bare, 10)] });
    assert.deepEqual(verdict(click, on, { allowedOnce: bare }), refuse('covered'));
    assert.deepEqual(verdict(click, reading(bare), { allowedOnce: bare }), ALLOW);
  });

  it('refuses a point with no window under it', () => {
    assert.deepEqual(verdict({ kind: 'click', at: { x: 900, y: 900 } }), refuse('noTarget'));
    assert.deepEqual(verdict(click, reading(EDIT, { windows: [] })), refuse('noTarget'));
    assert.deepEqual(verdict({ kind: 'click', at: { x: Number.NaN, y: 300 } }), refuse('noTarget'));
  });

  it('refuses a point in the menu bar, on the Dock or off the screen, whatever window is there', () => {
    const on = reading(EDIT, { windows: [OVERLAY, windowOf(EDIT, 10, { bounds: { x: 0, y: 0, width: 4000, height: 1169 } })] });
    for (const at of [{ x: 300, y: 10 }, { x: 300, y: 1140 }, { x: 2000, y: 300 }]) assert.deepEqual(verdict({ kind: 'click', at }, on), refuse('noTarget'), `${at.x},${at.y}`);
  });

  it('refuses a point the Dock holds above its overlay level (Mission Control, a stack)', () => {
    const on = reading(EDIT, { windows: [{ ...OVERLAY, layer: 18 }, windowOf(EDIT, 10)] });
    assert.equal(verdict(click, on).do, 'ask');
  });
});

describe('ownerAt', () => {
  it('gives the first window holding the point, front to back, past the overlay of the Dock', () => {
    assert.equal(ownerAt(reading(), INSIDE)?.owner, 'TextEdit');
    assert.equal(ownerAt(reading(), { x: 699, y: 499 })?.owner, 'TextEdit');
    assert.equal(ownerAt(reading(), { x: 700, y: 499 }), null);
  });
});

describe('apps that ask at each action, agreed or not', () => {
  const ACTING: ComputerAction[] = [click, type, press('Return'), { kind: 'look' }];
  const each: [string, ComputerApp[]][] = [
    ['passwords', ['com.apple.keychainaccess', 'com.apple.Passwords', 'com.apple.Passwords.MenuBarExtra', 'com.1password.1password', 'com.agilebits.onepassword7', 'com.bitwarden.desktop', 'com.dashlane.dashlanephonefinal', 'com.lastpass.LastPass', 'org.keepassxc.keepassxc', 'me.proton.pass.electron', 'in.sinew.Enpass-Desktop', 'com.nordpass.macos', 'com.markmcguill.strongbox.mac', 'com.keepersecurity.passwordmanager', 'com.hicknhacksoftware.MacPass'].map((id) => app(id, id))],
    ['system', ['com.apple.systempreferences'].map((id) => app(id, id))],
    ['terminal', ['com.apple.Terminal', 'com.googlecode.iterm2', 'net.kovidgoyal.kitty', 'org.alacritty', 'io.alacritty', 'com.github.wez.wezterm', 'dev.warp.Warp-Stable', 'com.mitchellh.ghostty', 'co.zeit.hyper', 'org.tabby', 'com.raphaelamorim.rio', 'dev.commandline.waveterm', 'com.termius-dmg.mac'].map((id) => app(id, id))],
    ['code', ['com.microsoft.VSCode', 'com.microsoft.VSCodeInsiders', 'com.todesktop.230313mzl4w4u92', 'dev.zed.Zed', 'com.apple.dt.Xcode', 'com.jetbrains.WebStorm'].map((id) => app(id, id))],
    ['automation', ['com.apple.ScriptEditor2', 'com.apple.Automator', 'com.apple.shortcuts', 'com.raycast.macos', 'com.runningwithcrayons.Alfred'].map((id) => app(id, id))],
    ['atrium', ['io.github.fantomiald.open-space', 'com.github.Electron'].map((id) => app(id, id))],
    ['unidentified', [app('', 'Some tool')]],
  ];

  for (const [reason, apps] of each) {
    it(`${reason}: a card at each action, for this action only`, () => {
      for (const protectedApp of apps) {
        const agreed = new Set([protectedApp.bundleId]);
        for (const action of ACTING) {
          assert.deepEqual(verdict(action, reading(protectedApp), {}, agreed), ask(protectedApp, true, reason), `${protectedApp.name} ${action.kind}`);
        }
        if (protectedApp.bundleId) assert.deepEqual(verdict({ kind: 'open', app: protectedApp }, reading(), {}, agreed), ask(protectedApp, true, reason));
      }
    });
  }

  it('lets the one action the user allowed through, and nothing else', () => {
    const terminal = app('com.apple.Terminal', 'Terminal');
    assert.deepEqual(verdict(type, reading(terminal), { allowedOnce: terminal }), ALLOW);
    assert.deepEqual(verdict({ kind: 'open', app: terminal }, reading(), { allowedOnce: terminal }), ALLOW);
    const settings = app('com.apple.systempreferences', 'System Settings');
    assert.deepEqual(verdict(type, reading(settings), { allowedOnce: terminal }), ask(settings, true, 'system'));
  });

  it('still checks the point of an action the user allowed once', () => {
    const terminal = app('com.apple.Terminal', 'Terminal');
    const on = reading(terminal, { windows: [OVERLAY, windowOf(FIGMA, 11), windowOf(terminal, 10)] });
    assert.deepEqual(verdict(click, on, { allowedOnce: terminal }), ask(FIGMA, false, 'new'));
    assert.deepEqual(verdict(press('cmd+tab'), reading(terminal), { allowedOnce: terminal }), refuse('shortcut'));
  });

  it('takes the app in front for Atrium while a page of Atrium says it is in front', () => {
    const chrome = app('com.google.Chrome', 'Google Chrome');
    const agreed = new Set([chrome.bundleId]);
    assert.deepEqual(verdict(click, reading(chrome), {}, agreed), ALLOW);
    assert.deepEqual(verdict(click, reading(chrome), { atriumInFront: true }, agreed), ask(chrome, true, 'atrium'));
    assert.deepEqual(verdict({ kind: 'open', app: EDIT }, reading(chrome), { atriumInFront: true }), ALLOW);
  });

  it('takes a web browser for Atrium while a page of Atrium is on screen without the focus, and no other app', () => {
    const chrome = app('com.google.Chrome', 'Google Chrome');
    assert.deepEqual(verdict(click, reading(chrome), { atriumShown: true }, new Set([chrome.bundleId])), ask(chrome, true, 'atrium'));
    assert.deepEqual(verdict(click, reading(), { atriumShown: true }), ALLOW);
  });

  it('says what the Finder can do, and asks for it once', () => {
    const finder = app('com.apple.finder', 'Finder');
    assert.deepEqual(verdict(click, reading(finder)), ask(finder, false, 'files'));
    assert.deepEqual(verdict(click, reading(finder), {}, new Set([finder.bundleId])), ALLOW);
  });
});

/**
 * The windows of a real Mac with two screens (macOS 27.2), front to back: the menu bars, the Dock, two apps, the widgets.
 * macOS counts the menu bar of the second screen in its usable area.
 */
const SCREENS = [{ x: 0, y: 39, width: 1800, height: 1130 }, { x: 1800, y: 0, width: 1920, height: 1018 }];
const realMac = (...above: ScreenWindow[]): Reading => reading(EDIT, {
  usable: SCREENS,
  windows: [
    windowOf(app('', 'Window Server'), 1, { layer: 24, bounds: { x: 1800, y: 0, width: 1920, height: 30 } }),
    windowOf(app('', 'Window Server'), 1, { layer: 24, bounds: { x: 0, y: 0, width: 1800, height: 39 } }),
    windowOf(app('com.apple.dock', 'Dock'), 2, { layer: 20, bounds: { x: 1800, y: 0, width: 1920, height: 1080 } }),
    ...above,
    windowOf(EDIT, 10, { bounds: { x: 2013, y: 77, width: 603, height: 505 } }),
    windowOf(app('com.apple.Terminal', 'Terminal'), 31, { bounds: { x: 1836, y: 86, width: 573, height: 887 } }),
    windowOf(FIGMA, 32, { bounds: { x: 0, y: 39, width: 1800, height: 1068 } }),
    windowOf(app('com.apple.notificationcenterui', 'Notification Centre'), 3, { layer: -2147483601, bounds: { x: 8, y: 47, width: 180, height: 180 } }),
  ],
});
const OVER_EDIT = { x: 2100, y: 200, width: 400, height: 300 };

describe('a panel over the app in front, which may take the keys without coming in front', () => {
  const floating = (of: ComputerApp) => ({ do: 'refuse', why: 'floating', app: { bundleId: of.bundleId, name: of.name } });
  const LAUNCHER = app('com.example.launcher', 'Launcher');

  it('refuses to type or press, whatever app it is of, and names it', () => {
    for (const panel of [LAUNCHER, app('com.1password.1password', '1Password'), app('com.googlecode.iterm2', 'iTerm2'), app('', 'Some tool')]) {
      for (const layer of [3, 8, 25, 101]) {
        const on = realMac(windowOf(panel, 30, { layer, bounds: OVER_EDIT }));
        for (const action of [type, press('Return')]) assert.deepEqual(verdict(action, on), floating(panel), `${panel.name} ${layer} ${action.kind}`);
      }
    }
  });

  it('refuses with the panel on the other screen: the keys go to it from there too', () => {
    assert.deepEqual(verdict(type, realMac(windowOf(LAUNCHER, 30, { layer: 8, bounds: { x: 500, y: 300, width: 750, height: 470 } }))), floating(LAUNCHER));
  });

  it('refuses with a panel at the level of ordinary windows, laid over the window in front', () => {
    assert.deepEqual(verdict(type, realMac(windowOf(LAUNCHER, 30, { bounds: OVER_EDIT }))), floating(LAUNCHER));
  });

  it('refuses while the Dock shows more than its strip (Mission Control, a stack)', () => {
    const dock = app('com.apple.dock', 'Dock');
    assert.deepEqual(verdict(type, realMac(windowOf(dock, 2, { layer: 18, bounds: OVER_EDIT }))), floating(dock));
  });

  it('types with the ordinary windows of other apps behind or on another screen', () => {
    assert.deepEqual(verdict(type, realMac()), ALLOW);
    assert.deepEqual(verdict(type, realMac(windowOf(FIGMA, 30, { bounds: { x: 0, y: 39, width: 1700, height: 1000 } }))), ALLOW);
  });

  it('types with what takes no key: icons of the menu bar, notifications, input methods, the capture bar, the save panel, Atrium', () => {
    const harmless: [ComputerApp, Partial<ScreenWindow>][] = [
      [LAUNCHER, { layer: 25, bounds: { x: 3000, y: 0, width: 30, height: 30 } }],
      [app('com.apple.notificationcenterui', 'Notification Centre'), { layer: 21 }],
      [app('com.apple.inputmethod.Kotoeri.RomajiTyping', 'Japanese'), { layer: 2147483625 }],
      [app('org.example.inputmethod.Pinyin', 'Pinyin'), { layer: 101 }],
      [app('com.apple.TextInputUI.xpc.CursorUIViewService', 'CursorUIViewService'), { layer: 101 }],
      [app('com.apple.TextInputMenuAgent', 'TextInputMenuAgent'), { layer: 101 }],
      [app('com.apple.screencaptureui', 'Screenshot'), { layer: 101 }],
      [app('com.apple.WindowManager', 'WindowManager'), { layer: 5 }],
      [app('com.apple.appkit.xpc.openAndSavePanelService', 'Open and Save Panel Service'), {}],
      [app('', 'Window Server'), { layer: 101 }],
      [app('io.github.fantomiald.open-space', 'Atrium'), { layer: 3 }],
    ];
    for (const [of, over] of harmless) assert.deepEqual(verdict(type, realMac(windowOf(of, 30, { bounds: OVER_EDIT, ...over }))), ALLOW, of.name || 'unnamed');
  });

  it('tells an icon in the menu bar of any screen from what hangs below the bar', () => {
    const icon = (y: number, height: number) => ({ layer: 25, bounds: { x: 3000, y, width: 30, height } });
    const spotlight = app('com.apple.Spotlight', 'Spotlight');
    for (const each of [LAUNCHER, app('com.apple.controlcenter', 'Control Center'), spotlight]) {
      assert.deepEqual(verdict(type, realMac(windowOf(each, 30, icon(0, 30)))), ALLOW, each.name);
    }
    assert.deepEqual(verdict(type, realMac(windowOf(LAUNCHER, 30, icon(30, 300)))), floating(LAUNCHER));
    assert.deepEqual(verdict(type, realMac(windowOf(LAUNCHER, 30, icon(0, 300)))), floating(LAUNCHER));
    assert.deepEqual(verdict(type, realMac(windowOf(spotlight, 30, icon(10, 60)))), refuse('systemWindow'));
  });

  it('types with a panel of the app in front itself', () => {
    assert.deepEqual(verdict(type, realMac(windowOf(EDIT, 10, { layer: 3, bounds: OVER_EDIT }))), ALLOW);
  });

  it('still looks, opens and clicks beside the panel', () => {
    const on = realMac(windowOf(LAUNCHER, 30, { layer: 8, bounds: { x: 500, y: 300, width: 750, height: 470 } }));
    for (const action of [{ kind: 'look' }, { kind: 'open', app: EDIT }, { kind: 'click', at: { x: 2100, y: 200 } }] as ComputerAction[]) assert.deepEqual(verdict(action, on), ALLOW, action.kind);
  });
});

describe('what is never done, even asked', () => {
  const system: [string, string][] = [
    ['com.apple.SecurityAgent', 'SecurityAgent'], ['com.apple.UserNotificationCenter', 'UserNotificationCenter'],
    ['com.apple.LocalAuthentication.UIAgent', 'coreautha'], ['com.apple.loginwindow', 'loginwindow'], ['com.apple.Spotlight', 'Spotlight'],
    ['com.apple.accessibility.universalAccessAuthWarn', 'universalAccessAuthWarn'], ['com.apple.coreservices.uiagent', 'CoreServicesUIAgent'],
  ];

  it('refuses every action while one of macOS’s security windows or Spotlight is on screen', () => {
    for (const [bundleId, owner] of system) {
      for (const id of [bundleId, '']) {
        const on = reading(EDIT, { windows: [windowOf(app(id, owner), 40, { layer: 1000 }), windowOf(EDIT, 10)] });
        for (const action of ALL_ACTIONS) assert.deepEqual(verdict(action, on), refuse('systemWindow'), `${owner} ${id} ${action.kind}`);
      }
    }
  });

  it('refuses when one of them is in front, or is the app to open', () => {
    for (const [bundleId, name] of system) {
      const forbidden = app(bundleId, name);
      assert.deepEqual(verdict(type, reading(forbidden), { allowedOnce: forbidden }), refuse('systemWindow'), name);
      assert.deepEqual(verdict({ kind: 'open', app: forbidden }, reading(), { allowedOnce: forbidden }), refuse('systemWindow'), name);
    }
  });

  it('is not stopped by the icon of Spotlight in the menu bar', () => {
    const icon = windowOf(app('com.apple.Spotlight', 'Spotlight'), 40, { layer: 25, bounds: { x: 1600, y: 0, width: 30, height: 39 } });
    assert.deepEqual(verdict(type, reading(EDIT, { windows: [icon, windowOf(EDIT, 10)] })), ALLOW);
  });
});

describe('in doubt', () => {
  const every = (on: Reading | null, over: Partial<GateContext> = {}) => ALL_ACTIONS.map((action) => verdict(action, on, over));
  const all = (why: string) => ALL_ACTIONS.map(() => refuse(why));

  it('refuses on a reading of 500 ms or more, from the future, or none', () => {
    assert.deepEqual(verdict(type, reading(EDIT, { at: NOW - 499 })), ALLOW);
    assert.deepEqual(every(reading(EDIT, { at: NOW - 500 })), all('stale'));
    assert.deepEqual(every(reading(EDIT, { at: NOW + 1000 })), all('stale'));
    assert.deepEqual(every(reading(EDIT, { at: Number.NaN })), all('stale'));
    assert.deepEqual(every(null), all('stale'));
  });

  it('refuses a reading without the usable areas: what is on screen cannot be told', () => {
    assert.deepEqual(every(reading(EDIT, { usable: [] })), all('stale'));
  });

  it('refuses with no app in front, or an empty one', () => {
    assert.deepEqual(every(reading(EDIT, { front: null })), all('noApp'));
    assert.deepEqual(every(reading(EDIT, { front: { pid: 0, bundleId: '', name: '' } })), all('noApp'));
  });

  it('refuses every action while a card waits, the user’s Allow included', () => {
    assert.deepEqual(every(reading(), { cardWaiting: true }), all('cardWaiting'));
    assert.deepEqual(every(reading(), { cardWaiting: true, allowedOnce: EDIT }), all('cardWaiting'));
  });

  it('only looks in plan mode', () => {
    assert.deepEqual(verdict({ kind: 'look' }, reading(), { planMode: true }), ALLOW);
    for (const action of ALL_ACTIONS.filter((each) => each.kind !== 'look')) assert.deepEqual(verdict(action, reading(), { planMode: true }), refuse('planMode'), action.kind);
  });

  it('neither opens, types, presses nor looks while a password field has the focus', () => {
    const on = reading(EDIT, { secure: true });
    for (const action of [{ kind: 'open', app: EDIT } as const, type, press('Return'), { kind: 'look' } as const]) assert.deepEqual(verdict(action, on), refuse('password'), action.kind);
    assert.deepEqual(verdict(click, on), ALLOW);
    assert.deepEqual(verdict(type, reading(EDIT, { secure: undefined as unknown as boolean })), refuse('password'));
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

describe('hasSecureField', () => {
  const field = (axRole: string | null, roleDescription: string | null) => ({ axRole, roleDescription });
  const NAME = 'champ de texte sécurisé';

  it('finds a password field by its role, or by the name macOS gives one', () => {
    const plain = field('AXTextField', 'champ de texte');
    assert.equal(hasSecureField([plain, field('AXSecureTextField', null)], NAME), true);
    assert.equal(hasSecureField([plain, field('AXTextField', 'Champ de texte sécurisé')], NAME), true);
    assert.equal(hasSecureField([plain, field('AXTextField', 'secure text field')], NAME), true);
    assert.equal(hasSecureField([plain, field(null, null)], NAME), false);
    assert.equal(hasSecureField([], NAME), false);
  });

  it('says yes when it cannot tell: no list, or no name of a password field', () => {
    assert.equal(hasSecureField(null, NAME), true);
    assert.equal(hasSecureField(undefined, NAME), true);
    assert.equal(hasSecureField([], ''), true);
  });
});

describe('takenBack', () => {
  const at = { x: 500, y: 500 };

  it('sees a pointer more than 4 px from where the last action left it', () => {
    assert.equal(takenBack(at, { x: 503, y: 500 }, false), false);
    assert.equal(takenBack(at, { x: 500, y: 504 }, false), false);
    assert.equal(takenBack(at, { x: 505, y: 500 }, false), true);
    assert.equal(takenBack(at, { x: 500, y: 495 }, false), true);
    assert.equal(takenBack(at, { x: 504, y: 504 }, false), true);
  });

  it('says nothing while an action is under way, nor before the first one', () => {
    assert.equal(takenBack(at, { x: 900, y: 900 }, true), false);
    assert.equal(takenBack(null, { x: 900, y: 900 }, false), false);
  });

  it('counts an unreadable pointer as taken back', () => {
    assert.equal(takenBack(at, { x: Number.NaN, y: 500 }, false), true);
  });
});
