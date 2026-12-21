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
      '2.2': {
        title: 'Atrium sorts itself',
        items: {
          rules: { title: 'Rules that sort for you', text: 'Based on the repository, the title or the PR, Atrium sets the tag and files the session. The PR status template follows In progress, To staging, To MEP and Done on its own.' },
          mcp: { title: 'Claude sets Atrium up for you', text: 'Rules, sections, tags, mods: ask a session and it configures everything over MCP.' },
          shift: { title: 'Shift-click, one window', text: 'Shift-click a session to close the other windows and open it full size.' },
          tags: { title: 'Safer tags', text: 'Renaming a tag renames it everywhere. A tag put on a session only joins your tags if you click the star.' },
        },
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', settings: 'Open the setting', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a phone', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', external: 'Set up external agents', connections: 'Open connections' },
  },
};
