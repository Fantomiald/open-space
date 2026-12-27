/** The /link page a phone opens from the QR code of Settings > Devices (src/link/main.ts): its own words, apart from the app's. */
export const link = {
  title: 'Lier ce navigateur',
  intro: 'Ce téléphone va demander l’accès à Snowkite sur ton ordinateur. Donne-lui un nom pour le reconnaître.',
  nameLabel: 'Nom de l’appareil',
  fallbackName: 'Téléphone',
  continue: 'Continuer',
  sending: 'Envoi…',
  check: 'Vérifie sur l’ordinateur',
  compare: 'Autorise ce téléphone sur l’ordinateur seulement s’il affiche le même code:',
  waiting: 'En attente de l’ordinateur…',
  linked: 'Lié. Ouverture de Snowkite…',
  /** why the phone was not linked: the server's reason, or the page's own */
  reasons: {
    refused: 'Ce code ne vaut plus: il a déjà servi, a expiré ou n’est pas le bon. Affiche un nouveau code dans Réglages > Appareils.',
    cancelled: 'Un autre appareil a utilisé le même code: la demande est annulée par sécurité. Affiche un nouveau code dans Réglages > Appareils.',
    expired: 'La demande a expiré. Affiche un nouveau code dans Réglages > Appareils et recommence.',
    full: 'Trop d’appareils sont déjà liés: retires-en un dans Réglages > Appareils.',
    denied: 'L’ordinateur a refusé ce téléphone.',
    busy: 'Trop d’essais: attends une minute, puis affiche un nouveau code.',
    network: 'L’ordinateur ne répond pas: vérifie que Tailscale est connecté sur le téléphone et sur l’ordinateur, puis recommence.',
    noCrypto: 'Ce navigateur ne sait pas garder de clé: ouvre ce lien dans Safari ou Chrome, à jour.',
  },
  /** opened without a code: how to get one, or why the phone has to be linked again */
  none: {
    plain: 'Ce navigateur n’est pas encore lié.',
    old: 'Snowkite lie maintenant chaque navigateur avec sa propre clé: l’ancien lien ne marche plus. Ce navigateur n’est pas lié.',
    key: 'Ce navigateur a perdu sa clé (ses données ont été effacées) ou l’appareil a été révoqué: il n’est plus lié.',
    how: 'Pour le lier: sur l’ordinateur, ouvre Réglages > Appareils, choisis « Lier un appareil » puis « Lier un téléphone », puis ouvre le lien du code QR dans ce navigateur.',
    otherBrowser: 'L’appareil photo ouvre le navigateur par défaut du téléphone. Pour lier un autre navigateur, copie le lien depuis l’appareil photo ou l’application de scan, puis colle-le dans ce navigateur.',
    installed: 'L’app de l’écran d’accueil a sa propre mémoire, séparée de Safari: elle se lie à part. Sur l’ordinateur, ouvre Réglages > Appareils, choisis « Lier un appareil » puis « Lier un téléphone », puis « Afficher le lien » et copie-le: il arrive dans le presse-papier du téléphone. Colle-le ici.',
  },
  paste: {
    label: 'Lien du code QR',
    placeholder: 'https://…/link#…',
    invalid: 'Ce n’est pas un lien de Réglages > Appareils.',
  },
};
