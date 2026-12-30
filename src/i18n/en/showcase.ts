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
      '3.2': {
        title: 'Snowkite, your way',
        items: {
          look: { title: 'A wallpaper behind the app', text: 'Put a picture behind your sessions: one of the five that come with it, or your own. The text stays easy to read, and a VS Code theme is imported in one click.' },
          banner: { title: 'A banner of your own', text: 'Say what you want to see in it, and an agent makes it. Then change it with a sentence.' },
          place: { title: 'On your files, or apart', text: 'One button says where the session works. A separate copy starts from a branch, a pull request or an issue.' },
          steer: { title: 'Talk to Claude without stopping it', text: 'It reads your message at its next step and goes on. When you deny a request, tell it why.' },
          resume: { title: 'Go on with what you started elsewhere', text: 'Claude Code and Codex conversations started in a terminal open here, from all your folders.' },
          accounts: { title: 'Several accounts for each agent', text: 'Codex, Kimi, Grok, Gemini and Copilot can have several, like Claude.' },
        },
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', tools: 'Plug in my tools', settings: 'Open the setting', liveSessions: 'Open the setting', sessionTabs: 'Switch to tabs', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a device', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', connections: 'Open connections' },
  },
};
