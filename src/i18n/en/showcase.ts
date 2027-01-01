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
      '3.5': {
        title: 'Say what you want, it is set up',
        items: {
          describe: { title: 'Describe it, an agent builds it', text: 'A pipeline, an automation, a dashboard or an agent: say what you want in a sentence, it is set up for you. Or start from a template.' },
          tours: { title: 'A tour on every page', text: 'A short tour in pictures shows what pipelines, automations, tools, mods and dashboards are for. The “?” opens it again.' },
          runs: { title: 'Your runs, live', text: 'One page for every pipeline you launched: who is working, what failed, and your go in one click.' },
          agents: { title: 'Your default agent, everywhere', text: 'Codex, Gemini or another: automations, pipelines and titles use the agent you picked.' },
          answers: { title: 'Answer from the list', text: 'Allow, refuse or pick an answer without opening the session.' },
        },
      },
    },
    actions: { automata: 'Open automations', mods: 'See my mods', tools: 'Plug in my tools', settings: 'Open the setting', liveSessions: 'Open the setting', sessionTabs: 'Switch to tabs', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a device', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', connections: 'Open connections', notch: 'Open the setting', memory: 'Open the memory' },
  },
};
