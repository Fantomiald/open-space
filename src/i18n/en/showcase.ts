import type { Dictionary } from '../index.ts';

export const showcase: Dictionary['showcase'] = {
  whatsNew: {
    title: 'What’s new',
    kicker: (version: string) => `Atrium ${version}`,
    fresh: 'New',
    history: 'Previous versions',
    back: 'Back to what’s new',
    onGitHub: 'On GitHub',
    close: 'Close',
    reopen: 'See what’s new',
    releases: {
      '2.11': {
        title: 'Your mobile app, in the session',
        thanks: 'Thanks to gcazin for the simulator.',
        items: {
          simulator: { title: 'iOS simulator and Android emulator', text: 'A tab next to the browser shows the device live. You touch it, so does the agent, and you see where it acts.' },
          launch: { title: 'Run the app in one click', text: 'Atrium builds, installs and opens the folder’s app. If it breaks, the session gets the error to fix.' },
          several: { title: 'Three devices side by side', text: 'The same app on an iPhone, an iPad and an Android, and one gesture repeated on all of them.' },
          jira: { title: 'Jira with your real statuses', text: 'The columns of your board, the details of your issues, and the columns you don’t need hidden.' },
          signedOut: { title: 'A signed out account shows', text: 'A Claude account that is signed out says so, with a button to sign in again.' },
        },
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', tools: 'Plug in my tools', settings: 'Open the setting', liveSessions: 'Open the setting', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a phone', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', connections: 'Open connections' },
  },
};
