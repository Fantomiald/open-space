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
      '2.4': {
        title: 'Your pipelines run scripts',
        items: {
          scripts: { title: 'Scripts in pipelines and automatons', text: 'A step can be a plain command, like your tests: Atrium runs it itself, with no agent and no tokens. An automaton can also start only when a script found something to do.' },
          recap: { title: 'While you were away', text: 'After 2 hours without you, Atrium opens on what needs you, what failed and what finished.' },
          comments: { title: 'Comment on the diff', text: 'Click a changed line, write your remark, and send them all to the session at once.' },
          images: { title: 'Claude gets pictures drawn', text: 'Codex, Gemini or OpenCode makes the image you ask Claude for. Turn it on in Settings > Accounts.' },
          cards: { title: 'Clearer pipelines', text: 'Each card says who takes over when a step fails, with no wasted space.' },
        },
        thanks: 'Thanks to gcazin, JbPons and mouhradBendjillali for this release.',
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', settings: 'Open the setting', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a phone', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', connections: 'Open connections' },
  },
};
