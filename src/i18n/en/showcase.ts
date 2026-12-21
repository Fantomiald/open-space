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
      '2.1': {
        title: 'One list, sorted your way',
        items: {
          list: { title: 'Your sessions in your sections', text: 'No more groups by state or project: create your sections, pin what matters, and what waits for you comes first. Sleeping sessions sit apart, at the bottom.' },
          menu: { title: 'Everything on right-click', text: 'On a session, a section or a mod, and with a long press on the phone. The list also sorts by tag, name or creation date.' },
          tags: { title: 'Your usual tags', text: 'Say when to use each one: the automatic tag picks from them first. Press T to open the tag menu.' },
          pipelines: { title: 'Clearer pipelines', text: 'One state for the whole pipeline, and the agents at work one click away in the header. A KO already picked up fits on one line.' },
          mods: { title: 'Your mods in the left bar', text: 'Pin up to six, one click opens them.' },
          phone: { title: 'Write right away on the phone', text: '“New session” opens with the field ready, and an arrow takes you back to the list.' },
        },
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', settings: 'Open the setting', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a phone', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', external: 'Set up external agents', connections: 'Open connections' },
  },
};
