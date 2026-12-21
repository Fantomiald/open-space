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
      '2.1': {
        title: 'Une seule liste, rangée comme tu veux',
        items: {
          list: { title: 'Tes sessions dans tes sections', text: 'Plus de groupes par état ni par projet: tu crées tes sections, tu épingles ce qui compte, et ce qui t’attend passe d’abord. La veille est rangée à part, en bas.' },
          menu: { title: 'Tout au clic droit', text: 'Sur une session, une section ou un mod, et par un appui long au téléphone. La liste se trie aussi par tag, nom ou date de création.' },
          tags: { title: 'Tes tags habituels', text: 'Note quand utiliser chacun: le tag automatique choisit d’abord parmi eux. La touche T ouvre le menu des tags.' },
          pipelines: { title: 'Des pipelines plus clairs', text: 'Un seul état pour tout le pipeline, et les agents au travail à portée de clic dans l’en-tête. Un KO déjà repris tient sur une ligne.' },
          mods: { title: 'Tes mods dans la barre de gauche', text: 'Épingles-en jusqu’à six, un clic les ouvre.' },
          phone: { title: 'Écris tout de suite au téléphone', text: '« Nouvelle session » s’ouvre avec le champ prêt, et une flèche ramène à la liste.' },
        },
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', settings: 'Ouvrir le réglage', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un téléphone', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', external: 'Régler les agents externes', connections: 'Ouvrir les connexions' },
  },
};
