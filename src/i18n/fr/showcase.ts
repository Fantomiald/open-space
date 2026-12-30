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
      '3.2': {
        title: 'Snowkite à ton goût',
        items: {
          look: { title: 'Un fond d’écran derrière l’app', text: 'Mets une image derrière tes sessions: une des cinq fournies, ou la tienne. Le texte reste lisible, et un thème VS Code s’importe en un clic.' },
          banner: { title: 'Ta propre bannière', text: 'Dis ce que tu veux y voir, un agent la fabrique. Elle se change ensuite d’une phrase.' },
          place: { title: 'Sur tes fichiers, ou à part', text: 'Un bouton dit où travaille la session. Une copie à part part d’une branche, d’une pull request ou d’une issue.' },
          steer: { title: 'Parle à Claude sans l’arrêter', text: 'Il lit ton message à sa prochaine étape et continue. Quand tu refuses une demande, dis-lui pourquoi.' },
          resume: { title: 'Reprends ce que tu as lancé ailleurs', text: 'Les conversations de Claude Code et de Codex commencées dans un terminal s’ouvrent ici, depuis tous tes dossiers.' },
          accounts: { title: 'Plusieurs comptes par agent', text: 'Codex, Kimi, Grok, Gemini et Copilot en ont plusieurs, comme Claude.' },
        },
      },
    },
    actions: { automata: 'Ouvrir les automates', mods: 'Voir mes mods', tools: 'Brancher mes outils', settings: 'Ouvrir le réglage', liveSessions: 'Ouvrir le réglage', sessionTabs: 'Passer aux onglets', dashboards: 'Ouvrir les dashboards', keys: 'Ouvrir les clés', accounts: 'Ouvrir les comptes', devices: 'Lier un appareil', shortcuts: 'Ouvrir les raccourcis', look: 'Choisir un thème', pipelines: 'Ouvrir les pipelines', connections: 'Ouvrir les connexions' },
  },
};
