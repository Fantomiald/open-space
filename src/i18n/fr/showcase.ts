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
      '3.1': {
        title: 'Montre à l’agent ce que tu veux changer',
        items: {
          element: { title: 'Un élément de la page dans ton message', text: 'Dans le navigateur d’une session, clique sur un élément de ta page: l’agent reçoit sa capture et sa description, et tu lui dis quoi changer.' },
          resume: { title: 'Le travail coupé reprend', text: 'Snowkite s’est arrêté en plein travail? Au lancement suivant, tes sessions et tes pipelines continuent.' },
          forges: { title: 'GitHub et GitLab en mods', text: 'Ce qui t’attend dans tous tes dépôts: pull requests à relire, les tiennes et tes issues. Une session s’ouvre dans le bon dossier.' },
          servers: { title: 'Tes serveurs sous les yeux', text: 'Chaque serveur lancé par une session montre son port, et se coupe d’un clic. Lance les commandes du projet depuis Outils.' },
          files: { title: 'Trouve et compare plus vite', text: 'Ouvre un fichier par son nom, cherche dans tout le projet ou le terminal, et compare en deux colonnes.' },
        },
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', tools: 'Brancher mes outils', settings: 'Ouvrir le réglage', liveSessions: 'Ouvrir le réglage', sessionTabs: 'Passer aux onglets', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un appareil', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', connections: 'Ouvrir les connexions' },
  },
};
