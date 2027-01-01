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
      '3.5': {
        title: 'Dis ce que tu veux, c’est monté',
        items: {
          describe: { title: 'Décris-le, un agent le construit', text: 'Un pipeline, un automate, un tableau de bord ou un agent: dis ce que tu veux en une phrase, il est monté pour toi. Ou pars d’un modèle prêt à lancer.' },
          tours: { title: 'Une visite sur chaque page', text: 'Une courte visite en images montre à quoi servent les pipelines, les automates, les outils, les mods et les tableaux de bord. Le « ? » la rouvre.' },
          runs: { title: 'Tes lancements en direct', text: 'Une page pour tous tes pipelines lancés: qui travaille, ce qui a échoué, et ton feu vert en un clic.' },
          agents: { title: 'Ton agent par défaut, partout', text: 'Codex, Gemini ou un autre: les automates, les pipelines et les titres prennent l’agent que tu as choisi.' },
          answers: { title: 'Réponds depuis la liste', text: 'Autorise, refuse ou choisis une réponse sans ouvrir la session.' },
        },
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', tools: 'Brancher mes outils', settings: 'Ouvrir le réglage', liveSessions: 'Ouvrir le réglage', sessionTabs: 'Passer aux onglets', dashboards: 'Ouvrir les tableaux de bord', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un appareil', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', connections: 'Ouvrir les connexions', notch: 'Ouvrir le réglage', memory: 'Ouvrir la mémoire' },
  },
};
