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
      '3.4': {
        title: 'Tes agents toujours sous les yeux',
        items: {
          notch: { title: 'Dans l’encoche de ton Mac', text: 'L’encoche de ton Mac dit qui travaille et qui t’attend. Autorise, réponds ou lance une session sans changer d’app. Sans encoche, c’est une petite pastille.' },
          memory: { title: 'Une mémoire pour tous tes agents', text: 'Claude, Codex et Gemini suivent les mêmes règles et gardent les mêmes notes sur un projet. Lis-les et corrige-les dans les réglages.' },
          recruit: { title: 'Un agent qui recrute', text: 'Dans un pipeline, un agent découpe le travail, choisit combien d’agents il lui faut et leur modèle. La suite les attend tous.' },
          icon: { title: 'Choisis ton icône', text: 'Sur Mac, cinq icônes pour le Dock: Sombre, Claire, Graphite, Nuit et Braise.' },
          blocks: { title: 'Chaque colonne dans son bloc', text: 'La liste, chaque session, les pipelines et les réglages ont leur propre cadre: tu vois où l’un finit et où l’autre commence.' },
        },
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', tools: 'Brancher mes outils', settings: 'Ouvrir le réglage', liveSessions: 'Ouvrir le réglage', sessionTabs: 'Passer aux onglets', dashboards: 'Ouvrir les tableaux de bord', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un appareil', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', connections: 'Ouvrir les connexions', notch: 'Ouvrir le réglage', memory: 'Ouvrir la mémoire' },
  },
};
