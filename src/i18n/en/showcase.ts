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
      '2.13': {
        title: 'From the first commit to the merge',
        items: {
          git: { title: 'The Git panel in five steps', text: 'Changes, review, pull request, the team’s feedback, merge: one page tells you where you are and what comes next.' },
          autopilot: { title: 'The autopilot', text: 'It commits, pushes, opens the pull request and fixes what blocks it. It stops after 3 tries or $2, and you take over whenever you want.' },
          mac: { title: 'Mac apps in the background', text: 'The agent works in an app without bringing it to the front. Your mouse stays yours, and you follow along in the Mac apps tab.' },
          agents: { title: 'More capable agents', text: 'They write to other sessions, start work on a linked computer and offer to connect a tool they are missing.' },
          logos: { title: 'A logo for each mod', text: 'Look for GitHub, Slack or another one in the mod’s settings, or import your own picture.' },
        },
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', tools: 'Plug in my tools', settings: 'Open the setting', liveSessions: 'Open the setting', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a device', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', connections: 'Open connections' },
  },
};
