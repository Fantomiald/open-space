((x, y, pick) => {
  const cut = (text, most) => { const flat = String(text ?? '').replace(/\s+/g, ' ').trim(); return flat.length > most ? `${flat.slice(0, most)}…` : flat; };
  let root = document, left = 0, top = 0, found = null;
  for (let depth = 0; depth < 20; depth++) {
    const at = root.elementFromPoint(x - left, y - top);
    if (!at || at === found) break;
    found = at;
    if (at.shadowRoot) { root = at.shadowRoot; continue; }
    const inside = at.tagName === 'IFRAME' && at.contentDocument;
    if (!inside) break;
    const frame = at.getBoundingClientRect();
    left += frame.left + at.clientLeft;
    top += frame.top + at.clientTop;
    root = inside;
  }
  if (!found) return null;
  const box = found.getBoundingClientRect();
  const kept = {};
  for (const name of ['id', 'class', 'role', 'aria-label', 'data-testid', 'name', 'type', 'href', 'src', 'alt', 'title', 'placeholder', 'for']) {
    const value = found.getAttribute(name);
    if (value) kept[name] = cut(value, 200);
  }
  const element = {
    tag: found.tagName.toLowerCase(), attributes: kept,
    box: { x: box.left + left, y: box.top + top, width: box.width, height: box.height }, view: { width: innerWidth, height: innerHeight },
  };
  if (!pick) return JSON.stringify(element);
  const step = (node) => {
    const tag = node.tagName.toLowerCase(), scope = node.getRootNode();
    const only = (selector) => scope.querySelectorAll(selector).length === 1;
    const testId = node.getAttribute('data-testid');
    if (testId && only(`[data-testid="${CSS.escape(testId)}"]`)) return { text: `[data-testid="${CSS.escape(testId)}"]`, whole: true };
    if (node.id && only(`#${CSS.escape(node.id)}`)) return { text: `#${CSS.escape(node.id)}`, whole: true };
    const same = node.parentElement ? [...node.parentElement.children].filter((each) => each.tagName === node.tagName) : [];
    return { text: same.length > 1 ? `${tag}:nth-of-type(${same.indexOf(node) + 1})` : tag, whole: false };
  };
  const path = [];
  let node = found;
  for (let depth = 0; node && depth < 40; depth++) {
    const { text, whole } = step(node);
    path.unshift(text);
    const parent = whole ? null : node.parentElement;
    if (parent) { path.unshift(' > '); node = parent; continue; }
    const scope = node.getRootNode();
    const host = scope.host ?? scope.defaultView?.frameElement;
    if (!host) break;
    path.unshift(' >>> ');
    node = host;
  }
  const looks = getComputedStyle(found);
  const styles = {};
  for (const name of ['color', 'background-color', 'font-family', 'font-size', 'font-weight', 'line-height', 'display', 'padding', 'margin', 'border', 'border-radius', 'gap']) styles[name] = cut(looks.getPropertyValue(name), 120);
  const copy = found.cloneNode(true);
  for (const each of [copy, ...copy.querySelectorAll('*')]) {
    if (['SCRIPT', 'STYLE', 'NOSCRIPT'].includes(each.tagName)) { if (each !== copy) each.remove(); continue; }
    if (['INPUT', 'TEXTAREA', 'SELECT', 'OPTION'].includes(each.tagName)) { each.removeAttribute('value'); if (each.tagName === 'TEXTAREA') each.textContent = ''; }
  }
  const typed = found.matches('input, textarea, select') || found.isContentEditable;
  return JSON.stringify({ ...element, url: cut(location.href.split(/[?#]/)[0], 500), selector: path.join('').slice(-600), text: typed ? '' : cut(found.innerText, 400), html: cut(copy.outerHTML, 1500), styles });
})
