export const IS_WINDOWS = typeof navigator !== 'undefined' && /Win/i.test(navigator.platform);
/** The page runs in the desktop app (its window is Electron's), not in a browser. */
export const IN_APP = typeof navigator !== 'undefined' && /Electron/.test(navigator.userAgent);
export const IS_MAC = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform);

/** The modifier shown for app shortcuts: Command on Apple platforms, Control elsewhere. */
export const MODIFIER = IS_MAC ? '⌘' : 'Ctrl';
/** A shortcut as shown to the user: ⌘E on a Mac, Ctrl+E elsewhere. */
export const shortcut = (key: string) => (IS_MAC ? `⌘${key}` : `Ctrl+${key}`);
/** The Option key as shown to the user: ⌥ on a Mac, Alt elsewhere. */
export const OPTION = IS_MAC ? '⌥' : 'Alt';
export const SHIFT = IS_MAC ? '⇧' : 'Shift';
export const PINCH_KEY = IS_MAC ? OPTION : MODIFIER;
export const pinches = (event: { altKey: boolean; ctrlKey: boolean }, mac = IS_MAC) => (mac ? event.altKey : event.ctrlKey);
