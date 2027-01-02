(() => {
  const make = () => {
    const kept = new Map();
    const own = {
      getItem: (key) => kept.get(String(key)) ?? null,
      setItem: (key, value) => void kept.set(String(key), String(value)),
      removeItem: (key) => void kept.delete(String(key)),
      clear: () => kept.clear(),
      key: (at) => [...kept.keys()][at] ?? null,
    };
    return new Proxy({}, {
      get: (_, key) => (key === 'length' ? kept.size : own[key] ?? kept.get(key)),
      set: (_, key, value) => { kept.set(String(key), String(value)); return true; },
      deleteProperty: (_, key) => { kept.delete(key); return true; },
      has: (_, key) => key in own || kept.has(key),
      ownKeys: () => [...kept.keys()],
      getOwnPropertyDescriptor: (_, key) => (kept.has(key) ? { value: kept.get(key), writable: true, enumerable: true, configurable: true } : undefined),
    });
  };
  for (const name of ['localStorage', 'sessionStorage']) {
    try { window[name].length; } catch { Object.defineProperty(window, name, { value: make(), configurable: true }); }
  }
  try { document.cookie; } catch { Object.defineProperty(document, 'cookie', { get: () => '', set: () => {}, configurable: true }); }
})();
