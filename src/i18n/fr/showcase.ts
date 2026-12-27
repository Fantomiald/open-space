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
      '2.14': {
        title: 'Tes sessions en onglets',
        items: {
          tabs: { title: 'Les sessions ouvertes en onglets', text: 'Toutes tes sessions dans une seule barre, rangées par section. Tu choisis entre fenêtres et onglets dans les réglages.' },
          next: { title: 'La prochaine qui t’attend', text: '⌘J, ou Ctrl+J, ouvre la prochaine session qui attend ta réponse. Un réglage peut aussi l’ouvrir dès que tu as répondu.' },
          rail: { title: 'Un rail à ta façon', text: 'Glisse tes mods épinglés dans l’ordre que tu veux, et masque d’un clic droit les pages dont tu ne te sers pas.' },
          simulator: { title: 'Le temps restant d’un lancement', text: 'Le simulateur dit combien de temps il reste, d’après les derniers lancements de la même app.' },
          icons: { title: '84 icônes de plus pour les mods', text: 'Cherche un mot dans les réglages du mod: ticket, panier, café…' },
        },
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', tools: 'Brancher mes outils', settings: 'Ouvrir le réglage', liveSessions: 'Ouvrir le réglage', sessionTabs: 'Passer aux onglets', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un appareil', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', connections: 'Ouvrir les connexions' },
  },
};
