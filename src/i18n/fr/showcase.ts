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
      '2.10': {
        title: 'Ton agent se sert de ton Mac',
        items: {
          computer: { title: 'Les apps du Mac', text: 'Active-les dans une session: l’agent ouvre Notes, Slack ou Figma, regarde la fenêtre, clique et tape. Tu le suis en direct.' },
          agree: { title: 'Rien sans ton accord', text: 'Il demande avant chaque app. Pour Terminal ou VS Code, il montre ce qu’il va taper, à chaque fois.' },
          stop: { title: 'Bouge la souris, il s’arrête', text: 'Tu reprends la main quand tu veux, et Stop coupe tout.' },
          mods: { title: 'Tes mods sur tes comptes', text: 'Jira et Linear passent par la page Outils. Un mod en fabrication montre ses étapes et son temps.' },
          logos: { title: '56 logos de plus', text: 'Presque tous tes outils ont le leur. Pour les autres, mets ton image.' },
        },
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', tools: 'Brancher mes outils', settings: 'Ouvrir le réglage', liveSessions: 'Ouvrir le réglage', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un téléphone', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', connections: 'Ouvrir les connexions' },
  },
};
