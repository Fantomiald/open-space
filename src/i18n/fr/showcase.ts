export const showcase = {
  whatsNew: {
    title: 'Quoi de neuf',
    kicker: (version: string) => `Atrium ${version}`,
    fresh: 'Nouveau',
    history: 'Versions précédentes',
    back: 'Retour aux nouveautés',
    onGitHub: 'Sur GitHub',
    close: 'Fermer',
    /** the button in the settings' About that opens it again */
    reopen: 'Voir les nouveautés',
    releases: {
      '2.7': {
        title: 'Plus de sessions à la fois',
        items: {
          live: { title: 'Choisis ta limite', text: 'De 3 à 40 sessions en vie en même temps. Le réglage montre les places prises et prévient si c’est lourd pour ton ordinateur.' },
          kept: { title: 'Toujours une place pour toi', text: '2 places sont gardées pour les sessions que tu ouvres. Automates et pipelines attendent leur tour.' },
          webhooks: { title: 'Webhooks en parallèle', text: 'Choisis combien de runs un webhook lance à la fois, de 1 à 20. Les autres appels attendent.' },
          wakes: { title: 'Chacun se réveille à son tour', text: 'Un agent en veille attend une place pour se réveiller, et lit alors ce qu’il a reçu.' },
        },
        thanks: 'Merci à JbPons.',
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', settings: 'Ouvrir le réglage', liveSessions: 'Ouvrir le réglage', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un téléphone', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', connections: 'Ouvrir les connexions' },
  },
};
