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
      '2.10': {
        title: 'Your agent uses your Mac',
        items: {
          computer: { title: 'Mac apps', text: 'Turn them on in a session: the agent opens Notes, Slack or Figma, looks at the window, clicks and types. You follow it live.' },
          agree: { title: 'Nothing without your yes', text: 'It asks before each app. For Terminal or VS Code, it shows what it is about to type, every time.' },
          stop: { title: 'Move the mouse, it stops', text: 'You take over whenever you want, and Stop ends everything.' },
          mods: { title: 'Your mods on your accounts', text: 'Jira and Linear go through the Tools page. A mod being made shows its steps and its time.' },
          logos: { title: '56 more logos', text: 'Almost all your tools have theirs. For the others, use your own picture.' },
        },
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', tools: 'Plug in my tools', settings: 'Open the setting', liveSessions: 'Open the setting', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a phone', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', connections: 'Open connections' },
  },
};
