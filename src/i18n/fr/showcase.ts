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
      '2.9': {
        title: 'Ta pull request, sans quitter Atrium',
        items: {
          git: { title: 'Le panneau Git', text: 'À côté de la session: ce qui a changé, le commit, le push, puis la PR avec sa CI et ses commentaires. Un clic demande à l’agent de réparer.' },
          tools: { title: 'Une connexion, tous tes agents', text: 'Linear, Jira, Notion, Sentry et d’autres: connecte-toi une fois, l’outil marche avec Claude, Codex, Gemini et les autres.' },
          accounts: { title: 'Deux boîtes, deux comptes', text: 'Le même outil peut avoir plusieurs connexions. Tu choisis quel compte ou quel agent ouvre laquelle.' },
          mods: { title: 'Des mods prêts à installer', text: 'Kanban, coûts, Jira, Linear, Sentry. Ou décris l’écran que tu veux, un agent le construit.' },
          mentions: { title: '@ un outil', text: 'Tape @Linear ou @Sentry dans un message: l’agent sait duquel se servir.' },
        },
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', tools: 'Brancher mes outils', settings: 'Ouvrir le réglage', liveSessions: 'Ouvrir le réglage', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un téléphone', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', connections: 'Ouvrir les connexions' },
  },
};
