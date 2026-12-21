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
      '2.3': {
        title: 'Claude, Codex, Gemini: tu choisis',
        items: {
          agents: { title: 'Chaque session sur l’agent de ton choix', text: 'Codex, Gemini, Kimi, OpenCode ou ton propre agent ACP: ils sont dans la même liste que tes comptes Claude, dans le menu de chaque session.' },
          handoff: { title: 'Change d’agent, garde le fil', text: 'L’agent qui reprend reçoit ce qui s’est dit avant lui. Claude retrouve sa conversation à son retour.' },
          limit: { title: 'La limite de Claude n’arrête plus tout', text: 'Une session arrêtée peut continuer sur un autre agent, puis revenir sur Claude.' },
          local: { title: 'Des modèles sur ton ordinateur', text: 'Claude Code tourne aussi sur un modèle local, avec Ollama ou LM Studio.' },
        },
        thanks: 'Merci à gcazin et JbPons pour cette version.',
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', settings: 'Ouvrir le réglage', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un téléphone', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', connections: 'Ouvrir les connexions' },
  },
};
