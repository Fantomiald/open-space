const KEPT = 100;
const SCOPE = 'cp-diagram-scope';
const drawn = new Map<string, string | null>();
let shown = 0;

function show(block: HTMLElement, svg: string | null) {
  if (svg === null || block.dataset.drawn) return;
  const frame = document.createElement('div');
  frame.className = 'cp-diagram';
  frame.innerHTML = svg.replaceAll(SCOPE, `cp-diagram-${shown++}`);
  block.prepend(frame);
  block.dataset.drawn = 'true';
}

async function draw(block: HTMLElement, source: string) {
  const { diagramSvg } = await import('../lib/diagram.ts');
  const svg = await diagramSvg(source, SCOPE, getComputedStyle(block).getPropertyValue('--font-ui').trim());
  drawn.set(source, svg);
  if (drawn.size > KEPT) drawn.delete(drawn.keys().next().value!);
  if (block.isConnected) show(block, svg);
}

export function drawDiagrams(root: HTMLElement) {
  for (const block of root.querySelectorAll<HTMLElement>('[data-diagram]')) {
    const source = block.querySelector('code')?.textContent ?? '';
    const known = drawn.get(source);
    if (known === undefined) void draw(block, source).catch(() => undefined);
    else show(block, known);
  }
}
