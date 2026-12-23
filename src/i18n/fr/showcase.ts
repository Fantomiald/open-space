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
      '2.12': {
        title: 'Reviens en arrière, sans rien perdre',
        thanks: 'Merci à JbPons pour le deuxième ordinateur.',
        items: {
          rewind: { title: 'Revenir avant un message', text: 'Clic droit sur un message: la conversation repart de là, avec les fichiers d’avant si tu veux. « Annuler » remet tout.' },
          fork: { title: 'Repartir dans une nouvelle session', text: 'Tente une autre piste depuis n’importe quel message. La session d’origine ne bouge pas.' },
          retry: { title: 'Réessayer avec un autre modèle', text: 'Relance la dernière réponse et passe d’une version à l’autre.' },
          quote: { title: 'Citer et envoyer', text: 'Sélectionne un passage pour le citer, ou envoie un message à une autre session.' },
          machine: { title: 'Un deuxième ordinateur', text: 'Des sessions sur un VPS ou un Mac mini, suivies d’ici. Elles continuent quand ton ordinateur dort.' },
          pipelines: { title: 'Des pipelines plus complets', text: 'Pièces jointes, dictée, rapports entiers et pages publiées, dans la conversation du groupe.' },
        },
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', tools: 'Brancher mes outils', settings: 'Ouvrir le réglage', liveSessions: 'Ouvrir le réglage', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un appareil', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', connections: 'Ouvrir les connexions' },
  },
};
