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
      '1.54': {
        title: 'Atrium, redesigned',
        items: {
          cards: { title: 'Card-based interface', text: 'Each area of the screen is a dark card on an almost black background. Buttons, menus, fields and badges have the same shape everywhere, mods included.' },
          dictation: { title: 'Dictate a message', text: 'The field’s microphone: click to dictate, click again to transcribe, or hold it to talk. The text is added to the field, it is never sent automatically.' },
          automata: { title: 'Clearer automatons', text: 'The week’s numbers and a timeline from -24 h to +24 h in one card, the filters at the top of the list, a cleaner detail view.' },
          dashboards: { title: 'More room for mods', text: 'No side list: dashboards become tabs, mods take the full width and “Create a mod” adds the mod to the open dashboard.' },
          phone: { title: 'The same design on a phone', text: 'The phone and a narrow window use the computer’s cards, in one column.' },
          theme: { title: 'All of a theme’s colors', text: 'On top of the 6 base colors, set a style’s surfaces, text and state colors.' },
        },
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', settings: 'Open the setting', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a phone', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', external: 'Set up external agents', connections: 'Open connections' },
  },
};
