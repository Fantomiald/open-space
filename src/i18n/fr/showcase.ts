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
      '2.8': {
        title: 'Le résultat, en une carte',
        items: {
          card: { title: 'Avant, après, d’un coup d’œil', text: 'Quand un agent finit un changement visible, il montre ses captures côte à côte. Tu dois choisir ? Il t’en montre une par option.' },
          checks: { title: 'Des tests vraiment passés', text: 'Pour un bug ou une API, la carte montre les vérifications. Atrium lit leur résultat lui-même, un clic ouvre la sortie.' },
          compare: { title: 'Superpose deux images', text: 'Ouvre une image et fais glisser: idéal pour comparer une maquette et son rendu.' },
          versions: { title: 'Seulement quand il faut', text: 'Une carte refaite devient une v2 et l’ancienne se replie. Une question ou un renommage n’en a pas.' },
        },
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', settings: 'Ouvrir le réglage', liveSessions: 'Ouvrir le réglage', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un téléphone', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', connections: 'Ouvrir les connexions' },
  },
};
