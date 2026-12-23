// What `npm run machine` says (scripts/machine.ts), in the two languages Atrium speaks.
import type { AccessWait } from '../shared/access.ts';
import type { Language } from '../shared/i18n.ts';

const RUN = 'npm run machine --';

const en = {
  usage: `Usage: ${RUN} on|off|link|list|revoke <name>|status`,
  notRunning: (port: number, dir: string) => `Atrium is not running on port ${port} (data folder: ${dir}). Start it with: npm start`,
  refused: (port: number) => `Atrium on port ${port} refused this command: run it with the same OFFICE_DIR as the server.`,
  lost: 'Atrium stopped answering.',
  noAnswer: 'Atrium did not answer in time.',
  off: `Remote access is off. Turn it on with: ${RUN} on`,
  ready: (address: string) => `Remote access is ready: ${address}`,
  waiting: {
    starting: `Tailscale is still starting. Look again in a moment with: ${RUN} status`,
    noTailscale: 'Tailscale is not installed: get it from tailscale.com/download, sign in, then run this again.',
    signedOut: 'Tailscale is stopped or signed out: run "tailscale up" (with sudo on Linux), then run this again.',
    httpsOff: 'Tailscale refuses the https address: turn on "HTTPS Certificates" at login.tailscale.com/admin/dns, then run this again. On Linux your user may also need: sudo tailscale set --operator=$USER',
    taken: 'Another program uses port 443 of this computer’s Tailscale address (tailscale serve): stop it, then run this again.',
    failed: 'Tailscale could not serve the address. On Linux your user may need: sudo tailscale set --operator=$USER',
  } satisfies Record<AccessWait, string>,
  detail: (detail: string) => `Tailscale said: ${detail}`,
  full: (max: number) => `${max} devices are linked already, the most there can be: unlink one first.`,
  paste: 'On the other computer, open Settings > Devices > Link a device > “Drive another computer” and paste this address (good for 2 minutes):',
  asking: 'Waiting for it…',
  request: (name: string) => `“${name}” asks to be linked. It will get a terminal and the files of this computer, as much as an SSH session.`,
  compare: (digits: string) => `Check that it shows the same code: ${digits}`,
  confirm: 'Link it? y/N ',
  linked: (name: string) => `Linked: ${name}`,
  linkedElsewhere: (name: string) => `Linked: ${name}. It was accepted in Atrium, in Settings > Devices. To unlink it: ${RUN} revoke <name>`,
  notLinked: 'Not linked.',
  cancelled: `Not linked: the request was refused, cancelled or timed out. Start again with: ${RUN} link`,
  none: 'No computer is linked.',
  computer: (name: string, seen: string) => `${name} (last seen ${seen})`,
  unknown: (name: string) => `No linked computer is named “${name}”.`,
  revoked: (name: string) => `Unlinked: ${name}`,
};

const fr: typeof en = {
  usage: `Usage : ${RUN} on|off|link|list|revoke <nom>|status`,
  notRunning: (port, dir) => `Atrium ne tourne pas sur le port ${port} (dossier de données : ${dir}). Lance-le avec : npm start`,
  refused: (port) => `Atrium sur le port ${port} a refusé la commande : lance-la avec le même OFFICE_DIR que le serveur.`,
  lost: 'Atrium ne répond plus.',
  noAnswer: 'Atrium n’a pas répondu à temps.',
  off: `L’accès à distance est éteint. Allume-le avec : ${RUN} on`,
  ready: (address) => `Accès à distance prêt : ${address}`,
  waiting: {
    starting: `Tailscale démarre encore. Regarde à nouveau dans un instant avec : ${RUN} status`,
    noTailscale: 'Tailscale n’est pas installé : prends-le sur tailscale.com/download, connecte-toi, puis relance cette commande.',
    signedOut: 'Tailscale est arrêté ou déconnecté : lance « tailscale up » (avec sudo sous Linux), puis relance cette commande.',
    httpsOff: 'Tailscale refuse l’adresse https : active « HTTPS Certificates » sur login.tailscale.com/admin/dns, puis relance cette commande. Sous Linux, ton utilisateur peut aussi avoir besoin de : sudo tailscale set --operator=$USER',
    taken: 'Un autre programme occupe le port 443 de l’adresse Tailscale de cet ordinateur (tailscale serve) : arrête-le, puis relance cette commande.',
    failed: 'Tailscale n’a pas pu servir l’adresse. Sous Linux, ton utilisateur peut avoir besoin de : sudo tailscale set --operator=$USER',
  },
  detail: (detail) => `Tailscale a répondu : ${detail}`,
  full: (max) => `${max} appareils sont déjà liés, le maximum : délie-en un d’abord.`,
  paste: 'Sur l’autre ordinateur, ouvre Réglages > Appareils > Lier un appareil > « Piloter un autre ordinateur » et colle cette adresse (valable 2 minutes) :',
  asking: 'En attente…',
  request: (name) => `« ${name} » demande à être lié. Il aura un terminal et les fichiers de cet ordinateur, autant qu’une session SSH.`,
  compare: (digits) => `Vérifie qu’il affiche le même code : ${digits}`,
  confirm: 'Le lier ? o/N ',
  linked: (name) => `Lié : ${name}`,
  linkedElsewhere: (name) => `Lié : ${name}. Il a été accepté dans Atrium, dans Réglages > Appareils. Pour le délier : ${RUN} revoke <nom>`,
  notLinked: 'Pas lié.',
  cancelled: `Pas lié : la demande a été refusée, annulée ou a expiré. Recommence avec : ${RUN} link`,
  none: 'Aucun ordinateur n’est lié.',
  computer: (name, seen) => `${name} (vu le ${seen})`,
  unknown: (name) => `Aucun ordinateur lié ne s’appelle « ${name} ».`,
  revoked: (name) => `Délié : ${name}`,
};

export const WORDS: Record<Language, typeof en> = { en, fr };
