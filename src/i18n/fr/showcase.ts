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
      '2.2': {
        title: 'Atrium range tout seul',
        items: {
          rules: { title: 'Des règles qui rangent pour toi', text: 'Selon le dépôt, le titre ou la PR, Atrium pose le tag et range la session. Le modèle Statut de PR suit In progress, To staging, To MEP et Done tout seul.' },
          mcp: { title: 'Claude règle Atrium pour toi', text: 'Règles, sections, tags, mods: demande à une session, elle configure tout par MCP.' },
          shift: { title: 'Maj clic, une seule fenêtre', text: 'Maj clic sur une session ferme les autres fenêtres et l’ouvre en grand.' },
          tags: { title: 'Des tags plus sûrs', text: 'Renommer un tag le renomme partout. Un tag posé sur une session n’entre dans tes tags que si tu cliques l’étoile.' },
        },
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', settings: 'Ouvrir le réglage', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un téléphone', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', external: 'Régler les agents externes', connections: 'Ouvrir les connexions' },
  },
};
