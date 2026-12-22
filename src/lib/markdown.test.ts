import assert from 'node:assert/strict';
import test from 'node:test';
import { diagramSvg } from './diagram.ts';
import { mdToHtml } from './markdown.ts';

const FENCE = '```';

test('callouts: title, icon and Markdown inside, any other quote left as a quote', () => {
  const html = mdToHtml('> [!TIP]\n> Use **this**.\n>\n> - one');
  assert.match(html, /<div class="cp-callout" data-kind="tip" role="note"><svg class="cp-icon"[\s\S]*<\/svg><div class="cp-callout__body"><p class="cp-callout__title">[^<]+<\/p>/);
  assert.match(html, /<p>Use <strong>this<\/strong>\.<\/p>[\s\S]*<li>one<\/li>/);
  for (const kind of ['NOTE', 'IMPORTANT', 'WARNING', 'CAUTION']) assert.match(mdToHtml(`> [!${kind}]\n> x`), new RegExp(`data-kind="${kind.toLowerCase()}"`));
  for (const quote of ['> plain', '> [!OTHER]\n> x', '> [!NOTE] same line', '> see [!NOTE]']) assert.match(mdToHtml(quote), /^<blockquote>/);
});

test('sections: closed, with Markdown inside, nested and followed by the rest of the message', () => {
  const html = mdToHtml('Before\n<details>\n<summary>The **title**</summary>\n\n| a |\n|---|\n| 1 |\n\n<details><summary>Inner</summary>\n\ndeep\n\n</details>\n\n> [!NOTE]\n> x\n\n</details>\n\nAfter');
  assert.match(html, /^<p>Before<\/p>\n<details><summary><svg class="cp-icon".*?<\/svg><span>The <strong>title<\/strong><\/span><\/summary><div class="cp-section"><table>/);
  assert.match(html, /<span>Inner<\/span><\/summary><div class="cp-section"><p>deep<\/p>\n<\/div><\/details>\n<div class="cp-callout"/);
  assert.match(html, /<\/details>\n<p>After<\/p>\n$/);
});

test('sections: tags shown as code are not sections, and do not close one', () => {
  const shown = mdToHtml(`${FENCE}html\n<details><summary>x</summary>y</details>\n${FENCE}`);
  assert.doesNotMatch(shown, /<details/);
  assert.match(shown, /&lt;details&gt;&lt;summary&gt;x/);
  const html = mdToHtml(`<details><summary>x</summary>\n\nthe \`</details>\` tag\n\n${FENCE}html\n</details>\n${FENCE}\n\nend\n\n</details>\n\nafter`);
  assert.match(html, /<p>end<\/p>\n<\/div><\/details>\n<p>after<\/p>/);
});

test('sections: no attribute, no HTML in the title or the content', () => {
  const attribute = mdToHtml('<details onclick="alert(1)"><summary>x</summary>y</details>');
  assert.doesNotMatch(attribute, /<details/);
  assert.match(attribute, /&lt;details onclick=&quot;alert\(1\)&quot;&gt;/);
  assert.doesNotMatch(mdToHtml('<details><summary onclick="alert(1)">x</summary>y</details>'), /<details|<summary/);
  const script = mdToHtml('<details><summary><script>alert(1)</script></summary>\n\n<img src=x onerror=alert(1)>\n\n[a](javascript:alert(1))\n\n</details>');
  assert.match(script, /<span>&lt;script&gt;alert\(1\)&lt;\/script&gt;<\/span><\/summary>/);
  assert.doesNotMatch(script, /<script|<img|<a /);
});

test('sections: one never closed goes to the end, and a pile of them stays bounded', () => {
  assert.match(mdToHtml('<details><summary>x</summary>\n\nstill writing'), /<p>still writing<\/p>\n<\/div><\/details>\n$/);
  assert.doesNotMatch(mdToHtml('<details>\n<summary>half a ti'), /<details/);
  assert.equal(mdToHtml('<details><summary>x</summary>\n\n'.repeat(5000)).match(/<details>/g)?.length, 8);
});

test('a color code gets its square, only when it is one', () => {
  for (const color of ['#FF5733', '#abc', '#AABBCCDD']) assert.match(mdToHtml(`\`${color}\``), new RegExp(`fill="${color}"/></svg>${color}</code>`));
  for (const code of ['#ABCD', '#GGGGGG', '#12345', '#FF5733;x', 'x #FF5733', '#fff" onload="x']) assert.doesNotMatch(mdToHtml(`\`${code}\``), /<svg/);
  assert.match(mdToHtml('`<b>`'), /<code>&lt;b&gt;<\/code>/);
});

test('a diagram is drawn only once its block is closed; its text stays there to copy', () => {
  assert.doesNotMatch(mdToHtml(`${FENCE}mermaid\ngraph TD\nA --> B`), /data-diagram/);
  const html = mdToHtml(`${FENCE}mermaid\ngraph TD\nA --> B\n${FENCE}`);
  assert.match(html, /data-diagram/);
  assert.match(html, /A --&gt; B/);
  assert.match(html, /data-copy/);
  assert.match(mdToHtml(`<details><summary>x</summary>\n\n${FENCE}mermaid\npie\n${FENCE}\n\n</details>`), /data-diagram/);
});

test('a diagram: nothing for a wrong one, colors left to the page for a right one', async () => {
  for (const source of ['graph TD\nA -->', 'hello', '', 'graph TD\nA[abc']) assert.equal(await diagramSvg(source, 'd'), null);
  const svg = await diagramSvg('graph TD\nA[Début] --> B', 'd');
  assert.match(svg ?? '', /var\(--mermaid-mainBkg/);
  assert.doesNotMatch(svg ?? '', /prefers-color-scheme|width="100%"/);
  assert.match(svg ?? '', /style="max-width:100%;min-width:\d+px/);
  assert.match(await diagramSvg('sequenceDiagram\nA->>B: x', 'd') ?? '', /<rect class="actor" fill="var\(--mermaid-mainBkg\)"/);
});

test('a diagram: a node its text paints light keeps a dark label in every theme', async () => {
  const svg = await diagramSvg('graph TD\nA[clair] --> B[sombre]\nB --> C[normal]\nstyle A fill:#fff\nstyle B fill:#123', 'd') ?? '';
  assert.match(svg, /<text fill="var\(--diagram-ink\)"[^>]*>clair/);
  assert.match(svg, /<text fill="#ffffff"[^>]*>sombre/);
  assert.match(svg, /<text x[^>]*>normal/);
});

test('a diagram: a table keeps light text on its own card, a timeline has round cards', async () => {
  const table = await diagramSvg('erDiagram\nCLIENT ||--o{ COMMANDE : passe\nCLIENT {\n string nom\n}', 'd') ?? '';
  assert.match(table, />CLIENT</);
  assert.doesNotMatch(table, /diagram-ink|class="divider" d="M[^M"]*Z/);
  assert.match(await diagramSvg('timeline\n2024 : Un', 'd') ?? '', /<rect class="node-bkg" x="[\d.]+" y="[\d.]+" width="190" height="[\d.]+"/);
});

test('a diagram cannot loosen its settings, link, load or run anything', async () => {
  const sources = [
    '%%{init: {"securityLevel": "loose", "theme": "forest", "secure": [], "themeCSS": "*{fill:url(https://evil.test)}"}}%%\ngraph TD\nA --> B',
    '---\nconfig:\n  theme: forest\n  securityLevel: loose\n  imageLabels: true\n---\ngraph TD\nA["<img src=/x.png>"] --> B',
    'graph TD\nA --> B\nclick A "https://evil.test"\nclick B "/logout"\nclick A call alert()',
    'graph TD\nA@{ img: "https://evil.test/a.png", label: "z" }\nB@{ img: "/a.png", label: "z" }\nA --> B',
    'graph TD\nA["<b onclick=alert(1)>x</b><script>alert(1)</script>"] --> B',
  ];
  for (const source of sources) {
    const svg = await diagramSvg(source, 'd');
    assert.ok(svg, source);
    assert.doesNotMatch(svg, /<(?:a|image|script|foreignObject|iframe)\b|\son\w+=|href=|url\(|evil|cde498/i);
    assert.match(svg, /var\(--mermaid-mainBkg/);
  }
});
