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
      '2.6': {
        title: 'Tes mods en pleine page',
        items: {
          page: { title: 'Un clic, toute la page', text: 'Un mod épinglé à gauche s’ouvre en grand. Un deuxième clic, ou Échap, et tes sessions reviennent comme tu les as laissées.' },
          rail: { title: 'Tes raccourcis à gauche', text: 'Clic droit dans le vide de la barre: ajoute un pipeline, un automate, une commande ou une session.' },
          menus: { title: 'Clic droit partout', text: 'Sessions, mods, automates, pipelines et leurs agents, dashboards, fichiers.' },
          windows: { title: 'Fenêtres plus souples', text: 'Tes largeurs restent quand tu en ouvres une autre, et ⌘⌥ + flèches les déplace.' },
        },
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', settings: 'Ouvrir le réglage', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un téléphone', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', connections: 'Ouvrir les connexions' },
  },
};
