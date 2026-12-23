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
      '2.11': {
        title: 'Ton app mobile, dans la session',
        thanks: 'Merci à gcazin pour le simulateur.',
        items: {
          simulator: { title: 'Simulateur iOS et émulateur Android', text: 'Un onglet à côté du navigateur montre l’appareil en direct. Tu le touches, l’agent aussi, et tu vois où il agit.' },
          launch: { title: 'Lancer l’app en un clic', text: 'Atrium compile, installe et ouvre l’app du dossier. Si ça casse, la session reçoit l’erreur à corriger.' },
          several: { title: 'Trois appareils côte à côte', text: 'La même app sur un iPhone, un iPad et un Android, et un geste refait sur tous.' },
          jira: { title: 'Jira avec tes vrais états', text: 'Les colonnes de ton tableau, le détail des tickets, et les colonnes en trop masquées.' },
          signedOut: { title: 'Compte déconnecté, ça se voit', text: 'Un compte Claude déconnecté est signalé, avec un bouton pour le reconnecter.' },
        },
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', tools: 'Brancher mes outils', settings: 'Ouvrir le réglage', liveSessions: 'Ouvrir le réglage', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un téléphone', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', connections: 'Ouvrir les connexions' },
  },
};
