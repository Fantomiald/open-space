// The same Chrome as the server's (server/drivers/src/browser/session/launch.rs), for the benches that drive one themselves.
import { existsSync } from 'node:fs';
import path from 'node:path';

const CHROMES = [
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  '/Applications/Chromium.app/Contents/MacOS/Chromium',
  '/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge',
  '/Applications/Brave Browser.app/Contents/MacOS/Brave Browser',
];

/** OFFICE_CHROME, else the first one installed. */
export function findChrome(env: NodeJS.ProcessEnv): string | null {
  const chosen = env.OFFICE_CHROME;
  if (chosen) return existsSync(chosen) ? chosen : null;
  const windows = [env.PROGRAMFILES, env['ProgramFiles(x86)'], env.LOCALAPPDATA].filter((folder): folder is string => !!folder).flatMap((folder) => [
    path.join(folder, 'Google', 'Chrome', 'Application', 'chrome.exe'),
    path.join(folder, 'Microsoft', 'Edge', 'Application', 'msedge.exe'),
    path.join(folder, 'BraveSoftware', 'Brave-Browser', 'Application', 'brave.exe'),
    path.join(folder, 'Chromium', 'Application', 'chrome.exe'),
  ]);
  return [...windows, ...CHROMES, '/usr/bin/google-chrome', '/usr/bin/chromium', '/usr/bin/chromium-browser'].find((file) => existsSync(file)) ?? null;
}
