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
      '2.8': {
        title: 'The result, in one card',
        items: {
          card: { title: 'Before and after at a glance', text: 'When an agent finishes a visible change, it shows its captures side by side. A choice to make? It shows one per option.' },
          checks: { title: 'Tests that really passed', text: 'For a bug or an API, the card shows the checks. Atrium reads their results itself, and a click opens the output.' },
          compare: { title: 'Lay two pictures over each other', text: 'Open a picture and slide: handy to compare a mockup with its result.' },
          versions: { title: 'Only when it helps', text: 'A card made again becomes a v2 and the older one folds. A question or a renaming has none.' },
        },
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', settings: 'Open the setting', liveSessions: 'Open the setting', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a phone', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', connections: 'Open connections' },
  },
};
