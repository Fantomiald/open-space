export interface Species { rows: string[]; colors: Record<string, string>; outline: string; wag: number; speed: number; minRows?: number }

export const AQUARIUM = {
  water: ['#08080a', '#090c13', '#0a111d', '#0c1727', '#0e1d31', '#11243c', '#142c48', '#173454', '#1b3d60', '#20476c', '#275379', '#2f6087', '#3a6f96', '#4a82a8'],
  sand: ['#241c16', '#3d3127', '#5a4936', '#7a6449', '#9d8260', '#bea27a', '#d8c196'],
  slate: ['#10141c', '#1e2532', '#2f3a4c', '#455468', '#617488', '#8698ad'],
  stone: ['#17120f', '#2e241d', '#4a3b30', '#6a5645', '#8d755d', '#b09679'],
  green: ['#0a1f17', '#113324', '#194a2f', '#22633a', '#2f7d42', '#46984a', '#6db457', '#a2d36a'],
  deepGreen: ['#0b2124', '#0f3030', '#14403a', '#1b5043', '#24604b'],
  redPlant: ['#3a1018', '#6e1f28', '#a8343a', '#d6584a', '#f08c6a'],
  coralRed: ['#2e0a12', '#6e1824', '#a82a34', '#dc4a44', '#f5806a'],
  coralSun: ['#2e180a', '#7a3a12', '#c0621e', '#ec9038', '#ffc56a'],
  brain: ['#1a1a0e', '#45431f', '#6d6a32', '#958f45', '#bcb466'],
  spongePurple: ['#1e0c2a', '#4a2066', '#7a3a9a', '#a85ec4', '#d89cee'],
  anemPink: ['#4a1430', '#8a2a5a', '#c84a86', '#ec7ab0', '#ffc4de'],
  anemOrange: ['#4a1a0a', '#9a3a14', '#d8662a', '#f4964a', '#ffd09a'],
  pebble: ['#1a0e0e', '#3c2220', '#5e3530', '#83504a', '#a8726a', '#c99a90'],
  crab: { L: '#f29062', R: '#d24c36', D: '#7e231d', E: '#140a0a' },
  snail: { s: '#3e2210', S: '#8a4f22', L: '#c98a3e', H: '#f2c472', b: '#9a8c70', B: '#d2c8a8', d: '#4e4636', e: '#1a1612' },
  bubbles: [
    { a: '#8cc0e4' },
    { h: '#e2f4ff', m: '#86bce2', d: '#5a92c0' },
    { h: '#cdeaff', m: '#6aa2cf' },
    { h: '#cdeaff', w: '#f4fbff', m: '#6aa2cf' },
  ] as Record<string, string>[],
  shell: { a: '#f2e2d2', b: '#d8b4a0', c: '#b88a78', d: '#8a6458' },
  plankton: ['#1d7f8a', '#3cc8c0', '#a6fff0'],
};

export type DaylightName = 'night' | 'dawn' | 'morning' | 'noon' | 'afternoon' | 'sunset' | 'dusk' | 'evening';
export interface DaylightStage { name: DaylightName; hour: number; tint: string; glow: string; rays: number; depth: number; activity: number; plankton: number }

export const DAYLIGHT: readonly DaylightStage[] = [
  { name: 'night', hour: 2, tint: '#46557e', glow: '#000004', rays: 0.2, depth: -1.6, activity: 0.3, plankton: 1 },
  { name: 'dawn', hour: 6.5, tint: '#aa9cb6', glow: '#22101a', rays: 0.5, depth: -0.7, activity: 0.6, plankton: 0.35 },
  { name: 'morning', hour: 9, tint: '#e6f0f4', glow: '#0e1612', rays: 0.95, depth: 0, activity: 1, plankton: 0 },
  { name: 'noon', hour: 13, tint: '#ffffff', glow: '#0a1a1c', rays: 1.3, depth: 0.5, activity: 1, plankton: 0 },
  { name: 'afternoon', hour: 16, tint: '#f6eedc', glow: '#18120a', rays: 1.05, depth: 0.2, activity: 0.95, plankton: 0 },
  { name: 'sunset', hour: 19, tint: '#f2b896', glow: '#2a1006', rays: 0.8, depth: -0.2, activity: 0.8, plankton: 0.1 },
  { name: 'dusk', hour: 20.5, tint: '#8e7aa6', glow: '#160a1c', rays: 0.35, depth: -0.9, activity: 0.6, plankton: 0.55 },
  { name: 'evening', hour: 22.5, tint: '#5a689a', glow: '#0a0a1e', rays: 0.25, depth: -1.3, activity: 0.45, plankton: 0.85 },
];

export type SpeciesName = 'clown' | 'neon' | 'tang' | 'gold' | 'angel' | 'yellow' | 'barb';
export const SPECIES: Record<SpeciesName, Species> = {
  clown: {
    rows: [
      'g....bw3bw...',
      'gg.w2bw3bwe3.',
      '2g2w2bw2bw221',
      '11.x1bx1bx11.',
      '1....bx1bx...'
    ],
    colors: { 1: '#b8461a', 2: '#ec7a2a', 3: '#ffa64c', w: '#ffffff', x: '#cdd6e0', b: '#16100e', e: '#07090c', g: '#ffb464' },
    outline: '#3e1406', wag: 1, speed: 3.5
  },
  neon: {
    rows: [
      'f..ssse.',
      '.fBBBBCC',
      'f..RRww.'
    ],
    colors: { s: '#8a9cab', B: '#25b4f0', C: '#9af2ff', R: '#e2343e', w: '#e6ecf0', f: '#a8b8c4', e: '#04060a' },
    outline: '#101c24', wag: 1, speed: 8
  },
  tang: {
    rows: [
      'Y.....24432....',
      'Yy..2bbbbb32e..',
      '.yy2b2222bb222.',
      '..ybb22bb222221',
      '.yy1bb11111111.',
      'yy..111111111..',
      'y.....11111....'
    ],
    colors: { 1: '#2048a8', 2: '#2f66d4', 3: '#4c8ef0', 4: '#a8d4ff', b: '#0a1024', y: '#e2ac1c', Y: '#ffe066', e: '#04060a' },
    outline: '#0a1440', wag: 2, speed: 6.5
  },
  gold: {
    rows: [
      'T.....gGg....',
      'TT....34332..',
      'ttT.233333e3.',
      '.tt2222222221',
      'ttT.12222222.',
      'TT....11111..',
      'T............'
    ],
    colors: { 1: '#c4501a', 2: '#ee8226', 3: '#ffaa48', 4: '#ffe2a6', t: '#f59a48', T: '#ffd08a', g: '#ffbc6a', G: '#ffe4b0', e: '#120804' },
    outline: '#4a1a06', wag: 2, speed: 3.2
  },
  angel: {
    rows: [
      '..fg......',
      '..fgb.....',
      '...gbf....',
      '...gbff...',
      'T...b43b..',
      'Tt.3b43b3.',
      'tt23b33be2',
      'Tt.2b22b2.',
      'T...b11b..',
      '...gbff...',
      '...gbf....',
      '..fgb.....',
      '..fg......'
    ],
    colors: { 1: '#7a8a9e', 2: '#a8b6c6', 3: '#d4dee8', 4: '#ffffff', b: '#141820', f: '#8495a8', g: '#c8d4e0', t: '#9aa9ba', T: '#d4dee8', e: '#d0482a' },
    outline: '#1a2030', wag: 1, speed: 4.5, minRows: 36
  },
  yellow: {
    rows: [
      '....gGg.....',
      '...g34433...',
      'T.23333333..',
      'Tw2333333e3.',
      'tw2222222221',
      't.12222221..',
      '...g11111...',
      '....ggg.....'
    ],
    colors: { 1: '#c99a12', 2: '#f0c42c', 3: '#ffdc4a', 4: '#fff4b0', w: '#ffffff', g: '#e0b020', G: '#fff0a0', t: '#e8b828', T: '#ffe070', e: '#120e04' },
    outline: '#4a3a06', wag: 1, speed: 4
  },
  barb: {
    rows: [
      'T..2332..',
      'TT2333e3.',
      'tt1222221',
      't..1111..'
    ],
    colors: { 1: '#9c1f26', 2: '#d6343a', 3: '#f2625a', e: '#120406', t: '#c03038', T: '#ff8a70' },
    outline: '#3a0a0c', wag: 1, speed: 5.5
  }
};
