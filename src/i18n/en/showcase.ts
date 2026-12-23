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
      '2.12': {
        title: 'Go back without losing anything',
        thanks: 'Thanks to JbPons for the second computer.',
        items: {
          rewind: { title: 'Go back before a message', text: 'Right-click a message: the conversation goes on from there, with the files as they were if you want. “Undo” brings it all back.' },
          fork: { title: 'Go on in a new session', text: 'Try another way from any message. The original session stays as it is.' },
          retry: { title: 'Try again with another model', text: 'Ask the last answer again, and switch from one version to the other.' },
          quote: { title: 'Quote and send', text: 'Select some text to quote it, or send a message to another session.' },
          machine: { title: 'A second computer', text: 'Sessions on a VPS or a Mac mini, followed from here. They go on while your computer sleeps.' },
          pipelines: { title: 'Fuller pipelines', text: 'Attachments, dictation, whole reports and published pages, in the group’s conversation.' },
        },
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', tools: 'Plug in my tools', settings: 'Open the setting', liveSessions: 'Open the setting', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a device', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', connections: 'Open connections' },
  },
};
