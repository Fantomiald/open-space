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
      '2.5': {
        title: 'Add the agent you want',
        items: {
          catalog: { title: 'Some forty more agents', text: 'Cursor, GitHub Copilot, Goose, Cline, Qwen Code, Mistral Vibe… One already installed is added in a click, else Atrium tells you how to install it.' },
          own: { title: 'As many agents as you want', text: 'Your own ACP command too: it no longer has a single slot.' },
          here: { title: 'Found on your computer', text: 'The agents already installed come first, in Add as in the onboarding.' },
          mention: { title: '“@” takes spaces', text: 'Type “@pull req” to find the session “Pull requests to review”.' },
        },
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', settings: 'Open the setting', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a phone', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', connections: 'Open connections' },
  },
};
