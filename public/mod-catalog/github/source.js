const source = {
  name: 'GitHub',
  sign: '#',
  words: {
    fr: {
      mine: 'Mes PR', back: 'Toutes les PR et issues', repo: 'Dépôt', repos: 'Tous les dépôts', search: 'Filtrer par titre, dépôt ou auteur',
      checks: { success: 'Tests passés', failure: 'Tests en échec', pending: 'Tests en cours' }, checksLabel: 'Tests', checksShort: { success: 'Passés', failure: 'En échec', pending: 'En cours', none: 'Aucun' },
      noReviewText: 'Les PR où ta relecture est demandée arrivent ici.', noMine: 'Aucune PR ouverte', noMineText: 'Celles que tu ouvres arrivent ici, tous dépôts confondus.',
      ask: {
        review: (number, title, url) => `Relis la PR #${number} « ${title} »: ${url}`,
        mine: (number, title, url) => `Reprends la PR #${number} « ${title} »: ${url}`,
        issues: (number, title, url) => `Traite l'issue #${number} « ${title} »: ${url}`,
      },
    },
    en: {
      mine: 'My PRs', back: 'All PRs and issues', repo: 'Repository', repos: 'Every repository', search: 'Filter by title, repository or author',
      checks: { success: 'Checks passed', failure: 'Checks failed', pending: 'Checks running' }, checksLabel: 'Checks', checksShort: { success: 'Passed', failure: 'Failed', pending: 'Running', none: 'None' },
      noReviewText: 'The PRs that ask for your review land here.', noMine: 'No open PR', noMineText: 'Those you open land here, whatever the repository.',
      ask: {
        review: (number, title, url) => `Review PR #${number} "${title}": ${url}`,
        mine: (number, title, url) => `Go on with PR #${number} "${title}": ${url}`,
        issues: (number, title, url) => `Work on issue #${number} "${title}": ${url}`,
      },
    },
  },
};
