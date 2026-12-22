import mermaid from 'mermaid';

const PALETTE_FILL = '#010203';
const PALETTE_STROKE = '#010204';
const SMALLEST_SCALE = 0.7;
const PIE_SCALE = 0.75;
const TABLE_OUTLINE = /(<path class="divider" d=")M[^MZ]*Z(?=M)/g;
const SQUARE_CARD = /<path class="node-bkg" d="M([-\d.]+),([-\d.]+)L\1,([-\d.]+)L([-\d.]+),\3L\4,\2Z"/g;
const TEXT_ON_FIXED_FILL = /(<(?:rect|circle|ellipse|path|polygon)\b[^>]* fill="(?!none|var\()[^"]*"[^>]*\/>)<text (?![^>]*fill=)/g;
const DARK_RULE = '@media (prefers-color-scheme:dark){svg[';

mermaid.initialize({
  theme: 'auto',
  themeVariables: { bkgColorArray: [PALETTE_FILL], borderColorArray: [PALETTE_STROKE] },
  sequence: { mirrorActors: false },
  securityLevel: 'stricter',
  secure: ['theme', 'themeVariables', 'themeCSS', 'look', 'darkMode', 'fontFamily', 'altFontFamily', 'fontSize', 'imageLabels'],
});

export async function diagramSvg(source: string, id: string, fontFamily?: string): Promise<string | null> {
  try {
    const { svg, width } = await mermaid.render(id, source, fontFamily ? { config: { fontFamily } } : undefined);
    const shownWidth = svg.includes('class="mermaid mermaid-pie"') ? width * PIE_SCALE : width;
    return svg
      .replace(/<\/?(?:a|image)\b[^>]*>/g, '')
      .replace('width="100%"', `width="${Math.ceil(shownWidth)}"`)
      .replace(/style="max-width:[^;"]*/, `style="max-width:100%;min-width:${Math.ceil(shownWidth * SMALLEST_SCALE)}px`)
      .replaceAll(PALETTE_FILL, 'var(--mermaid-mainBkg)')
      .replaceAll(PALETTE_STROKE, 'var(--mermaid-nodeBorder)')
      .replace(TABLE_OUTLINE, '$1')
      .replace(SQUARE_CARD, (_, left, bottom, top, right) => `<rect class="node-bkg" x="${left}" y="${top}" width="${right - left}" height="${bottom - top}"`)
      .replace(TEXT_ON_FIXED_FILL, '$1<text fill="var(--diagram-ink)" ')
      .replaceAll(DARK_RULE, '@media all{:root[data-scheme=dark] svg[');
  } catch {
    return null;
  }
}
