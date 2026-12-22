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
      '2.7': {
        title: 'More sessions at once',
        items: {
          live: { title: 'Pick your limit', text: 'From 3 to 40 live sessions at the same time. The setting shows the places taken and warns when it is heavy for your computer.' },
          kept: { title: 'Always a place for you', text: '2 places are kept for the sessions you open. Automatons and pipelines wait their turn.' },
          webhooks: { title: 'Webhooks side by side', text: 'Choose how many runs a webhook starts at once, from 1 to 20. Further calls wait.' },
          wakes: { title: 'Everyone wakes in turn', text: 'A sleeping agent waits for a place to wake up, then reads what it received.' },
        },
        thanks: 'Thanks to JbPons.',
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', settings: 'Open the setting', liveSessions: 'Open the setting', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a phone', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', connections: 'Open connections' },
  },
};
