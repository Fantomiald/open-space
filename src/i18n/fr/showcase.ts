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
      '2.5': {
        title: 'Ajoute l’agent que tu veux',
        items: {
          catalog: { title: 'Une quarantaine d’agents de plus', text: 'Cursor, GitHub Copilot, Goose, Cline, Qwen Code, Mistral Vibe… Un agent déjà installé s’ajoute en un clic, sinon Atrium t’indique comment l’installer.' },
          own: { title: 'Autant d’agents que tu veux', text: 'Ta propre commande ACP aussi: il n’y a plus une seule place pour elle.' },
          here: { title: 'Trouvés sur ton ordinateur', text: 'Les agents déjà installés passent en premier, dans Ajouter comme dans l’onboarding.' },
          mention: { title: '« @ » accepte les espaces', text: 'Tape « @pull req » pour trouver la session « Pull requests en attente ».' },
        },
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', settings: 'Ouvrir le réglage', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un téléphone', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', connections: 'Ouvrir les connexions' },
  },
};
