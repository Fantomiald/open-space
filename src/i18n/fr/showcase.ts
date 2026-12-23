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
      '2.13': {
        title: 'Du premier commit à la fusion',
        items: {
          git: { title: 'Le panneau Git en cinq étapes', text: 'Changements, relecture, pull request, retours de l’équipe, fusion: une seule page te dit où tu en es et quoi faire ensuite.' },
          autopilot: { title: 'L’autopilote', text: 'Il commite, pousse, ouvre la pull request et corrige ce qui bloque. Il s’arrête après 3 essais ou 2 $, et tu reprends la main quand tu veux.' },
          mac: { title: 'Les apps du Mac en arrière-plan', text: 'L’agent travaille dans une app sans la mettre devant. Ta souris reste à toi, et tu le suis dans l’onglet Apps du Mac.' },
          agents: { title: 'Des agents plus autonomes', text: 'Ils écrivent aux autres sessions, lancent du travail sur un ordinateur lié et te proposent de connecter un outil qui leur manque.' },
          logos: { title: 'Un logo pour chaque mod', text: 'Cherche GitHub, Slack ou un autre dans les réglages du mod, ou importe ton image.' },
        },
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', tools: 'Brancher mes outils', settings: 'Ouvrir le réglage', liveSessions: 'Ouvrir le réglage', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un appareil', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', connections: 'Ouvrir les connexions' },
  },
};
