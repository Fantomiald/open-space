import type { Festival } from '../../../shared/festivals.ts';
import type { PetKind } from '../../../shared/pets.ts';
import { plural } from '../index.ts';

export const room = {
  /** the user's name tag when the crew has no name for them */
  you: 'Toi',
  /** what the crew says at a birthday party (src/room/visitors.ts) */
  birthdayWish: (names: readonly string[]) => `Joyeux anniversaire ${names.join(' et ')} !`,
  subagent: 'Sous-agent',
  /** the card following the pointer over the door, the user's screen, the whiteboard or the numbers */
  /** Tab hid everything but the room: the hint to bring it back */
  bare: { before: 'Appuie sur', after: 'pour tout réafficher' },
  stack: {
    resizeColumns: 'Largeur des colonnes',
    resizeRows: 'Hauteur des fenêtres',
    resizeStack: 'Largeur des fenêtres',
    resizeTitle: 'Tirer pour redimensionner, double-clic pour répartir',
  },
  /** the line in the corner of the room until the room or a window was moved by hand */
  arrange: { title: 'Astuce', move: 'glisser: bouger la salle ou une fenêtre', zoom: 'molette: zoomer', close: 'Compris' },
  hint: { toLounge: 'Salle de repos', toOffice: 'Open space', openTerminal: 'Ouvrir un terminal', openBoard: 'Tableau : tes notes', openMods: 'Tes mods', newMods: 'Mods : du nouveau', openAutomata: 'Ouvrir les automates', toAutomata: 'Salle des automates', portalToOffice: 'Open space', startWith: (name: string) => `Lancer une session avec ${name}` },
  description: {
    lounge: (count: number) => `Salle de repos : ${plural(count, 'session au repos', 'sessions au repos')}.`,
    office: (count: number) => `Bureau : ${plural(count, 'session', 'sessions')} à leur poste.`,
    automata: (count: number, waiting = 0) => `Salle des automates : ${plural(count, 'automate', 'automates')} au travail${waiting ? `, ${plural(waiting, 'autre attend', 'autres attendent')} une capsule` : ''}.`,
    team: (count: number) => `Salle de réunion: ${plural(count, 'session', 'sessions')} autour de la table.`,
  },
  strip: { label: 'Salles', office: 'Open Space', working: 'au travail', waiting: 't’attend', show: (name: string) => `Afficher ${name}` },
  hidden: {
    more: (count: number) => `${plural(count, 'autre session', 'autres sessions')} sans place`,
    list: 'Sessions sans place',
  },
  /** before someone's words in a speech bubble */
  speaker: (label: string) => `${label} :`,
  /** what each pet says: a cat meows, a dog barks, the rubber duck listens to your bug, Rocky speaks in chords */
  petLines: {
    droid: ['Bip !', 'Bip-bouup !', 'Bidou-bip ?', 'Brrrip !', 'Bip bip.'],
    cat: ['Miaou !', 'Mrrrr…', 'Miaou ?', 'Mraou !'],
    dog: ['Ouaf ouaf !', 'Wouf !', 'Ouaf ?', 'Ouaf ouaf ouaf !'],
    duck: ['Coin coin !', 'Coin ?', 'Coin.', 'Coin coin coin !'],
    capybara: ['Tranquille.', 'Mmh.', 'Zen.', '…'],
    axolotl: ['Blub !', 'Bloup.', 'Blub blub ?'],
    rocky: ['♫ Amaze! Amaze! Amaze!', '♫ Fist my bump.', '♫ Good good good.', '♫ Happy happy happy!', '♫ You are friend, question?'],
    clawd: ['Tu as tout à fait raison !', 'Bonne question !', 'Excellente idée !', '✻ Mijote…', '✻ Cogite…', '✻ Infuse…', '✻ Peaufine…'],
    fox: ['Yip !', 'Kyah !', 'Yip yip ?', 'Ahouuu !'],
    redPanda: ['Hiii !', 'Snif snif.', 'Mmh ?', 'Hiii hiii !'],
    rabbit: ['Snif snif.', 'Grignote…', 'Hop !', 'Une carotte ?'],
    hedgehog: ['Snif snif.', 'Hrrf !', 'Pfff.', 'Snif ?'],
    owl: ['Hou hou !', 'Hou ?', 'Houuu…', 'Hou hou hou !'],
    parrot: ['Coco joli !', 'Commit ! Commit !', 'Crôââ !', 'Bonjour ! Bonjour !'],
    penguin: ['Couac !', 'Brrr.', 'Couac couac ?', 'Wiii !'],
    turtle: ['Doucement…', 'Mmh.', 'Rien ne sert de courir.', '…'],
    crab: ['Clac clac !', 'Clac ?', 'Tchic tchic.', 'Pince !'],
    octopus: ['Blop !', 'Huit bras, zéro bug.', 'Glou ?', 'Splash !'],
    firefly: ['Bzzz…', 'Bzz ?', '✧ Bzzz ✧', 'Zzz… bzz.'],
    ghostCat: ['Bouh… miaou.', 'Miaouuuu…', 'Ouuuh !', 'Miaou ?'],
    manekiNeko: ['Bienvenue !', 'Miaou ! Bonne fortune !', 'Que ça porte chance !', 'Maneki maneki !'],
    robotDog: ['Bip bip !', 'Ouaf.exe', 'Bip ?', 'Batterie : 100 %'],
    alien: ['Zorg bip !', 'Je viens en paix.', 'Zorg ?', 'Téléphone… maison.'],
    dragon: ['Rawr !', 'Grrr…', 'Fshhh !', 'Rawr ?'],
    slime: ['Splotch !', 'Gloup.', 'Plop ?', 'Squish !'],
    golem: ['Golem… aider.', 'Hmmm.', 'Golem… content.', 'Brrroum.'],
  } satisfies Record<Exclude<PetKind, 'none'>, readonly string[]>,
  /** the festivals' names, in the preview menu */
  festivals: {
    newYear: 'Nouvel An', epiphany: 'Épiphanie', chineseNewYear: 'Nouvel An chinois', candlemas: 'Chandeleur', valentine: 'Saint-Valentin',
    songkran: 'Songkran', easter: 'Pâques', mayDay: '1er mai', music: 'Fête de la musique', bastille: '14 juillet', summer: 'Été',
    birthday: 'Anniversaire', halloween: 'Halloween', christmas: 'Noël',
  } satisfies Record<Festival, string>,
};
