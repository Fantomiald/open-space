export const showcase = {
  whatsNew: {
    title: 'Quoi de neuf',
    kicker: (version: string) => `Snowkite ${version}`,
    fresh: 'Nouveau',
    history: 'Versions précédentes',
    back: 'Retour aux nouveautés',
    onGitHub: 'Sur GitHub',
    close: 'Fermer',
    /** the button in the settings' About that opens it again */
    reopen: 'Voir les nouveautés',
    releases: {
      '3.0': {
        title: 'Snowkite, refait en Rust',
        items: {
          native: { title: 'L’app réécrite en Rust', text: 'Atrium devient Snowkite, et l’app est réécrite: elle prend deux à trois fois moins de mémoire et ne se fige plus. Tes sessions, tes réglages et tes clés te suivent.' },
          dictation: { title: 'La dictée sur ton ordinateur', text: 'Parle dans un message, une nouvelle session ou une réponse: le texte s’écrit pendant que tu parles, et ta voix reste chez toi. ⌘D, ou Ctrl+D, la lance.' },
          list: { title: 'Réponds depuis la liste', text: 'Survole une session qui te pose une question ou demande une autorisation, et réponds sans l’ouvrir. Chaque ligne dit où elle en est.' },
          prompts: { title: 'Tes prompts enregistrés', text: 'Tape / puis leur nom dans un message. Ils marchent avec tous les agents.' },
          settings: { title: 'Des réglages plus clairs', text: 'Chaque page est refaite, et À propos met à jour tous tes agents.' },
        },
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', tools: 'Brancher mes outils', settings: 'Ouvrir le réglage', liveSessions: 'Ouvrir le réglage', sessionTabs: 'Passer aux onglets', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un appareil', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', connections: 'Ouvrir les connexions' },
  },
};
