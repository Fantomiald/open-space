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
      '2.4': {
        title: 'Tes pipelines lancent des scripts',
        items: {
          scripts: { title: 'Des scripts dans les pipelines et les automates', text: 'Une étape peut être une simple commande, comme tes tests: Atrium la lance lui-même, sans agent ni tokens. Un automate peut aussi ne démarrer que si un script a trouvé quelque chose à faire.' },
          recap: { title: 'Pendant ton absence', text: 'Après 2 h sans toi, Atrium s’ouvre sur ce qui t’attend, ce qui a raté et ce qui est fini.' },
          comments: { title: 'Commente le diff', text: 'Clique sur une ligne modifiée, écris ta remarque, et envoie-les toutes à la session en une fois.' },
          images: { title: 'Claude fait dessiner', text: 'Codex, Gemini ou OpenCode génère l’image demandée à Claude. À allumer dans Réglages > Comptes.' },
          cards: { title: 'Des pipelines plus clairs', text: 'Chaque carte dit qui reprend quand une étape échoue, sans espace perdu.' },
        },
        thanks: 'Merci à gcazin, JbPons et mouhradBendjillali pour cette version.',
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', settings: 'Ouvrir le réglage', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un téléphone', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', connections: 'Ouvrir les connexions' },
  },
};
