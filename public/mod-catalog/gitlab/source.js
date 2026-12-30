const source = {
  name: 'GitLab',
  sign: '!',
  words: {
    fr: {
      mine: 'Mes MR', back: 'Toutes les MR et issues', repo: 'Projet', repos: 'Tous les projets', search: 'Filtrer par titre, projet ou auteur',
      checks: { success: 'Pipeline réussi', failure: 'Pipeline en échec', pending: 'Pipeline en cours' }, checksLabel: 'Pipeline', checksShort: { success: 'Réussi', failure: 'En échec', pending: 'En cours', none: 'Aucun' },
      noReviewText: 'Les merge requests où ta relecture est demandée arrivent ici.', noMine: 'Aucune merge request ouverte', noMineText: 'Celles que tu ouvres arrivent ici, tous projets confondus.',
      ask: {
        review: (number, title, url) => `Relis la merge request !${number} « ${title} »: ${url}`,
        mine: (number, title, url) => `Reprends la merge request !${number} « ${title} »: ${url}`,
        issues: (number, title, url) => `Traite l'issue #${number} « ${title} »: ${url}`,
      },
    },
    en: {
      mine: 'My MRs', back: 'All MRs and issues', repo: 'Project', repos: 'Every project', search: 'Filter by title, project or author',
      checks: { success: 'Pipeline passed', failure: 'Pipeline failed', pending: 'Pipeline running' }, checksLabel: 'Pipeline', checksShort: { success: 'Passed', failure: 'Failed', pending: 'Running', none: 'None' },
      noReviewText: 'The merge requests that ask for your review land here.', noMine: 'No open merge request', noMineText: 'Those you open land here, whatever the project.',
      ask: {
        review: (number, title, url) => `Review merge request !${number} "${title}": ${url}`,
        mine: (number, title, url) => `Go on with merge request !${number} "${title}": ${url}`,
        issues: (number, title, url) => `Work on issue #${number} "${title}": ${url}`,
      },
    },
  },
};
