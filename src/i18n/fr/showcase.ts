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
      '1.54': {
        title: 'Atrium, redessiné',
        items: {
          cards: { title: 'Interface en cartes', text: 'Chaque zone de l’écran est une carte sombre sur un fond presque noir. Boutons, menus, champs et badges ont la même forme partout, mods compris.' },
          dictation: { title: 'Dicter un message', text: 'Le micro du champ: un clic pour dicter, un autre pour transcrire, ou maintiens-le pour parler. Le texte s’ajoute au champ, il n’est jamais envoyé automatiquement.' },
          automata: { title: 'Automates plus lisibles', text: 'Les chiffres de la semaine et une frise de -24 h à +24 h dans une seule carte, les filtres en tête de liste, un détail plus net.' },
          dashboards: { title: 'Plus de place pour les mods', text: 'Sans barre latérale: les dashboards passent en onglets, les mods prennent toute la largeur et « Créer un mod » ajoute le mod au dashboard ouvert.' },
          phone: { title: 'Le même design sur téléphone', text: 'Le téléphone et la fenêtre étroite reprennent les cartes de l’ordinateur, en une colonne.' },
          theme: { title: 'Toutes les couleurs d’un thème', text: 'En plus des 6 couleurs de base, règle les surfaces, le texte et les couleurs d’état d’un style.' },
        },
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', settings: 'Ouvrir le réglage', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un téléphone', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', external: 'Régler les agents externes', connections: 'Ouvrir les connexions' },
  },
};
