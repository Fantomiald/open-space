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
      '2.6': {
        title: 'Your mods, full page',
        items: {
          page: { title: 'One click, the whole page', text: 'A mod pinned on the left opens full size. Click again, or press Escape, and your sessions come back as you left them.' },
          rail: { title: 'Your shortcuts on the left', text: 'Right-click an empty spot of the bar: add a pipeline, an automaton, a command or a session.' },
          menus: { title: 'Right-click everywhere', text: 'Sessions, mods, automatons, pipelines and their agents, dashboards, files.' },
          windows: { title: 'Windows that adapt', text: 'Your widths stay when you open another one, and ⌘⌥ + arrows move them.' },
        },
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', settings: 'Open the setting', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a phone', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', connections: 'Open connections' },
  },
};
