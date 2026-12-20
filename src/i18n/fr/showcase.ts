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
      '2.0': {
        title: 'Open Space devient Atrium',
        items: {
          atrium: { title: 'Bienvenue dans Atrium', text: 'Un ADE pour piloter tes sessions Claude Code, avec une interface refaite de bout en bout et un nouveau logo. Le bureau en pixel art s’en va, seul l’aquarium reste en bas de l’écran.' },
          theme: { title: 'Des thèmes refaits, et un vrai thème clair', text: 'Chaque thème a été repris, surfaces comprises, et le thème clair est enfin complet.' },
          automata: { title: 'Un automate pas à pas', text: 'L’éditeur avance par étapes, avec un aperçu de ce que fera le run. Les alertes se ferment, et les versions précédentes restent restaurables.' },
          sections: { title: 'Des sections mieux rangées', text: 'Une section range d’office les sessions de ses tags. Ce qui t’attend passe en tête, puis le plus récent.' },
          phone: { title: 'Le téléphone, plus lisible', text: 'Des réglages hiérarchisés, des cibles à la taille du pouce, et un retour simple à la liste.' },
        },
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', settings: 'Ouvrir le réglage', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un téléphone', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', external: 'Régler les agents externes', connections: 'Ouvrir les connexions' },
  },
};
