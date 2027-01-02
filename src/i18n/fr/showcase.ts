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
      '3.6': {
        title: 'Tous tes agents, en direct',
        items: {
          swarm: { title: 'La page Swarm', text: 'Tes pipelines, tes sessions et leurs sous-agents travaillent sous tes yeux, autour du logo. Un clic ouvre la conversation, et tu réponds pendant que les autres continuent.' },
          keys: { title: 'Les onglets au clavier', text: '⌘T pour une nouvelle demande, ⌘W pour fermer, ⌘⇧T pour rouvrir, ⌘1 à ⌘9 pour passer de l’un à l’autre. Ctrl à la place de ⌘ sous Windows et Linux.' },
          rename: { title: 'Renomme un onglet', text: 'Un double clic sur l’onglet suffit. Un nom trop long défile jusqu’au bout sous la souris.' },
          point: { title: 'Montre un élément du simulateur', text: 'Clique sur un bouton ou un texte de l’écran: ton agent sait duquel tu parles, comme dans le navigateur.' },
          icons: { title: 'Des icônes plus claires', text: 'Celles du rail ont toutes le même poids, et chaque panneau latéral a la sienne.' },
        },
      },
    },
    actions: { swarm: 'Ouvrir Swarm', automata: 'Ouvrir les automates', mods: 'Voir mes mods', tools: 'Brancher mes outils', settings: 'Ouvrir le réglage', liveSessions: 'Ouvrir le réglage', sessionTabs: 'Passer aux onglets', dashboards: 'Ouvrir les tableaux de bord', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un appareil', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', connections: 'Ouvrir les connexions', notch: 'Ouvrir le réglage', memory: 'Ouvrir la mémoire' },
  },
};
