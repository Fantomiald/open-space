const NARROWEST = 0.4;
const WIDEST = 4;
const NAMED = /\b(21:9|16:9|16:10|9:21|9:16|10:16|4:3|3:4|3:2|2:3|5:4|4:5|3:1|1:3|2:1|1:2|1:1)\b/;
const SIZED = /\b(\d{3,4})\s*(?:px)?\s*[x×]\s*(\d{3,4})\b/i;
const WORDS: readonly [RegExp, number][] = [
  [/\b(square|carrée?)\b/i, 1],
  [/\b(landscape format|landscape orientation|horizontal|format paysage|widescreen|banner|bannière)\b/i, 3 / 2],
  [/\b(portrait format|portrait orientation|vertical|format portrait)\b/i, 2 / 3],
];

const held = (ratio: number) => Math.min(WIDEST, Math.max(NARROWEST, ratio));

export function askedRatio(prompt: string): number {
  const size = SIZED.exec(prompt);
  if (size) return held(Number(size[1]) / Number(size[2]));
  const named = NAMED.exec(prompt);
  if (named) {
    const [width, height] = named[1].split(':').map(Number);
    return held(width / height);
  }
  return WORDS.find(([word]) => word.test(prompt))?.[1] ?? 1;
}

export const pictureRatio = ({ width, height }: { width?: number; height?: number }): number | null => (width && height ? held(width / height) : null);
