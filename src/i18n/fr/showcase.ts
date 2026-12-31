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
      '3.3': {
        title: 'Un nouveau design',
        items: {
          today: { title: 'Ta journée en un coup d’œil', text: 'Toutes les pages parlent la même langue, et une nouvelle page d’accueil dit ce qui t’attend, ce qui tourne et ce qui est fini. Le logo en haut à gauche l’ouvre.' },
          tabs: { title: 'Tes onglets sur une seule barre', text: 'Les onglets, les tags, la pull request, Git et les outils tiennent sur une ligne.' },
          sections: { title: 'Des sections pour tes pipelines', text: 'Range tes pipelines et tes automates comme tes sessions: un clic droit, ou glisse-les.' },
          lighter: { title: 'Des runs qui démarrent plus légers', text: 'Un pipeline ou un automate peut partir sans les outils de Claude Code dont il n’a pas besoin.' },
          mods: { title: 'Des mods prêts tout de suite', text: 'GitHub, GitLab, Jira, Linear, Sentry et Coûts s’ouvrent sur leurs dernières données, puis se mettent à jour.' },
        },
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', tools: 'Brancher mes outils', settings: 'Ouvrir le réglage', liveSessions: 'Ouvrir le réglage', sessionTabs: 'Passer aux onglets', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un appareil', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', connections: 'Ouvrir les connexions' },
  },
};
