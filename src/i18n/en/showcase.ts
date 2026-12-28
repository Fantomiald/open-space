import type { Dictionary } from '../index.ts';

export const showcase: Dictionary['showcase'] = {
  whatsNew: {
    title: 'What’s new',
    kicker: (version: string) => `Snowkite ${version}`,
    fresh: 'New',
    history: 'Previous versions',
    back: 'Back to what’s new',
    onGitHub: 'On GitHub',
    close: 'Close',
    reopen: 'See what’s new',
    releases: {
      '3.0': {
        title: 'Snowkite, rebuilt in Rust',
        items: {
          native: { title: 'The app rewritten in Rust', text: 'Atrium becomes Snowkite, and the app is rewritten: it takes two to three times less memory and no longer freezes. Your sessions, settings and keys come with you.' },
          dictation: { title: 'Dictation on your computer', text: 'Speak in a message, a new session or an answer: the text is written as you talk, and your voice stays with you. ⌘D, or Ctrl+D, starts it.' },
          list: { title: 'Answer from the list', text: 'Hover a session that has a question or needs your permission, and answer without opening it. Each row says where it is at.' },
          prompts: { title: 'Your saved prompts', text: 'Type / then their name in a message. They work with every agent.' },
          settings: { title: 'Clearer settings', text: 'Every page is redone, and About updates all your agents.' },
        },
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', tools: 'Plug in my tools', settings: 'Open the setting', liveSessions: 'Open the setting', sessionTabs: 'Switch to tabs', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a device', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', connections: 'Open connections' },
  },
};
