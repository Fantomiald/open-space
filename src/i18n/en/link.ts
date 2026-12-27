import type { link as fr } from '../fr/link.ts';

export const link: typeof fr = {
  title: 'Link this browser',
  intro: 'This phone will ask for access to Snowkite on your computer. Give it a name to recognise it.',
  nameLabel: 'Device name',
  fallbackName: 'Phone',
  continue: 'Continue',
  sending: 'Sending…',
  check: 'Check on the computer',
  compare: 'Allow this phone on the computer only if it shows the same code:',
  waiting: 'Waiting for the computer…',
  linked: 'Linked. Opening Snowkite…',
  reasons: {
    refused: 'This code no longer works: it was already used, expired or is wrong. Show a new code in Settings > Devices.',
    cancelled: 'Another device used the same code: the request was cancelled to be safe. Show a new code in Settings > Devices.',
    expired: 'The request expired. Show a new code in Settings > Devices and start again.',
    full: 'Too many devices are already linked: remove one in Settings > Devices.',
    denied: 'The computer refused this phone.',
    busy: 'Too many tries: wait a minute, then show a new code.',
    network: 'The computer does not answer: check that Tailscale is connected on the phone and on the computer, then try again.',
    noCrypto: 'This browser cannot keep a key: open this link in an up-to-date Safari or Chrome.',
  },
  none: {
    plain: 'This browser is not linked yet.',
    old: 'Snowkite now links each browser with a key of its own: the old link no longer works. This browser is not linked.',
    key: 'This browser lost its key (its data was cleared) or the device was revoked: it is no longer linked.',
    how: 'To link it: on the computer, open Settings > Devices, choose “Link a device” then “Link a phone”, then open the QR code’s link in this browser.',
    otherBrowser: 'The camera opens the phone’s default browser. To link another browser, copy the link from the camera or scanner app, then paste it into this browser.',
    installed: 'The home screen app keeps its own data, apart from the browser: it is linked separately. On the computer, open Settings > Devices, choose “Link a device” then “Link a phone”, then “Show the link” and copy it: it lands in the phone’s clipboard. Paste it here.',
  },
  paste: {
    label: 'QR code link',
    placeholder: 'https://…/link#…',
    invalid: 'This is not a link from Settings > Devices.',
  },
};
