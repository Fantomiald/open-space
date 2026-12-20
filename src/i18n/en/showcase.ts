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
      '2.0': {
        title: 'Open Space is now Atrium',
        items: {
          atrium: { title: 'Welcome to Atrium', text: 'An ADE to drive your Claude Code sessions, with an interface rebuilt end to end and a new logo. The pixel art office is gone, only the aquarium stays at the bottom of the screen.' },
          theme: { title: 'Themes redone, and a real light theme', text: 'Every theme was reworked, surfaces included, and the light theme is finally complete.' },
          automata: { title: 'Automatons step by step', text: 'The editor moves in steps, with a preview of what the run will do. Alerts can be dismissed, and earlier versions stay restorable.' },
          sections: { title: 'Better sorted sections', text: 'A section files the sessions of its tags on its own. What waits for you comes first, then the latest.' },
          phone: { title: 'A clearer phone', text: 'Settings with a clear hierarchy, thumb-sized targets, and an easy way back to the list.' },
        },
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', settings: 'Open the setting', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a phone', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', external: 'Set up external agents', connections: 'Open connections' },
  },
};
