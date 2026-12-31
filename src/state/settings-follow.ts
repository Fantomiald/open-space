import type { Preferences } from '../../shared/protocol.ts';

type Folders = Partial<Pick<Preferences, 'roots' | 'defaultFolder'>>;

/** What of the folders shown follows what the server just said: a change not sent yet stays. */
export function followedFolders(sent: Folders, shown: Folders, told: Folders): Folders {
  const next: Folders = {};
  const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
  if (same(shown.roots, sent.roots) && !same(sent.roots, told.roots)) next.roots = told.roots;
  if (same(shown.defaultFolder, sent.defaultFolder) && !same(sent.defaultFolder, told.defaultFolder)) next.defaultFolder = told.defaultFolder;
  return next;
}
