window.source = (() => {
  const HOME = 'https://sentry.io';
  const PAGE = 50;
  const AT_ONCE = 3;
  const TIMEOUT_MS = 20_000;
  const DAY_MINUTES = 24 * 60;
  const STATUSES = { open: 'is:unresolved', resolved: 'is:resolved', ignored: 'is:ignored' };
  const SORTS = ['date', 'new', 'freq', 'user'];
  const SHORT_ID = /^[A-Z][A-Z0-9_]*(?:-[A-Z0-9_]+)+$/;
  let keys = null, region = null, running = 0, pausedUntil = 0;
  const waiting = [];

  const fail = (code, more = {}) => Object.assign(new Error(more.text ?? code), { reason: code === 'refused' ? 'disconnected' : 'failed', code, ...more });
  const trusted = (address) => {
    try {
      const url = new URL(address);
      return url.protocol === 'https:' && (url.hostname === 'sentry.io' || url.hostname.endsWith('.sentry.io')) ? url.origin : null;
    } catch { return null; }
  };
  function slugOf(given) {
    const text = String(given ?? '').trim();
    const [, inside] = /^(?:https?:\/\/)?([a-z0-9][a-z0-9_-]*)\.sentry\.io(?:[/?#]|$)/i.exec(text) ?? [];
    const slug = inside ?? text;
    if (!/^[a-z0-9][a-z0-9_-]*$/i.test(slug)) throw fail('organization');
    return slug;
  }
  const seconds = (header) => {
    const number = Number(header);
    if (header && Number.isFinite(number)) return Math.max(1, Math.ceil(number));
    const until = Date.parse(header ?? '');
    return Number.isNaN(until) ? null : Math.max(1, Math.ceil((until - Date.now()) / 1000));
  };
  const firstText = (value) => {
    if (typeof value === 'string') return value;
    if (!value || typeof value !== 'object') return '';
    for (const each of Object.values(value)) { const found = firstText(each); if (found) return found; }
    return '';
  };

  function turn() {
    if (running < AT_ONCE) { running += 1; return Promise.resolve(); }
    return new Promise((resolve) => waiting.push(resolve));
  }
  function done() {
    const next = waiting.shift();
    if (next) next(); else running -= 1;
  }

  async function ask(origin, path, { method = 'GET', query = [], body, signal } = {}) {
    if (!keys) throw fail('refused');
    const held = keys;
    const base = trusted(origin);
    if (!base) throw fail('address');
    await turn();
    try {
      signal?.throwIfAborted();
      if (Date.now() < pausedUntil) throw fail('limit', { wait: Math.ceil((pausedUntil - Date.now()) / 1000) });
      const search = new URLSearchParams(query.filter(([, value]) => value !== null && value !== undefined));
      const timeout = AbortSignal.timeout(TIMEOUT_MS);
      let answer;
      try {
        answer = await fetch(`${base}/api/0/${path}${search.size ? `?${search}` : ''}`, {
          method, credentials: 'omit', redirect: 'error', cache: 'no-store', referrerPolicy: 'no-referrer',
          signal: signal ? AbortSignal.any([signal, timeout]) : timeout,
          headers: { Authorization: `Bearer ${held.token}`, ...(body ? { 'Content-Type': 'application/json' } : {}) },
          ...(body ? { body: JSON.stringify(body) } : {}),
        });
      } catch { signal?.throwIfAborted(); throw fail('network'); }
      if (answer.status === 429) {
        const wait = seconds(answer.headers.get('Retry-After'));
        pausedUntil = Date.now() + (wait ?? 5) * 1000;
        throw fail('limit', { wait });
      }
      if (answer.status === 401) throw fail('refused');
      if (answer.status === 403) throw fail(method === 'GET' ? 'refused' : 'rights');
      if (answer.status === 404) throw fail('missing');
      const value = answer.status === 204 ? null : await answer.json().catch(() => null);
      if (!answer.ok) throw fail(answer.status >= 500 ? 'broken' : 'said', { text: firstText(value).slice(0, 300) });
      return { value, status: answer.status, headers: answer.headers };
    } finally { done(); }
  }

  function home() {
    region ??= (async () => {
      const { value } = await ask(HOME, `organizations/${keys.slug}/`, { query: [['detailed', '0']] }).catch((error) => { throw error.code === 'missing' ? fail('organization') : error; });
      const origin = trusted(value?.links?.regionUrl ?? HOME);
      if (!origin) throw fail('address');
      return origin;
    })();
    const asked = region;
    asked.catch(() => { if (region === asked) region = null; });
    return region;
  }
  const inOrganization = async (path, options) => {
    const { slug } = keys ?? {};
    const origin = await home();
    return ask(origin, `organizations/${slug}/${path}`, options);
  };
  const optional = (promise, fallback) => promise.catch((error) => { if (error.code === 'limit' || error.code === 'network') throw error; return fallback; });

  const actorOf = (actor) => (actor?.id ? { key: `${actor.type === 'team' ? 'team' : 'user'}:${actor.id}`, name: actor.name || actor.email || String(actor.id) } : null);
  function issueOf(raw) {
    const details = raw.statusDetails ?? {}, metadata = raw.metadata ?? {};
    const series = raw.stats?.['14d'];
    return {
      id: String(raw.id), shortId: raw.shortId ?? '', type: metadata.type || raw.title || raw.shortId || '', message: metadata.value || (metadata.type ? '' : raw.title) || '',
      title: raw.title ?? '', place: raw.culprit ?? '', level: raw.level ?? 'error', substatus: raw.substatus ?? null,
      status: raw.status === 'resolved' ? 'resolved' : raw.status === 'ignored' ? 'ignored' : 'open',
      priority: ['high', 'medium', 'low'].includes(raw.priority) ? raw.priority : null, assignee: actorOf(raw.assignedTo),
      project: { id: String(raw.project?.id ?? ''), slug: raw.project?.slug ?? '' },
      count: Number(raw.count) || 0, users: Number(raw.userCount) || 0, firstSeen: raw.firstSeen ?? null, lastSeen: raw.lastSeen ?? null,
      link: /^https:\/\//.test(raw.permalink ?? '') ? raw.permalink : null,
      details: { nextRelease: details.inNextRelease === true, release: typeof details.inRelease === 'string' ? details.inRelease : null, until: details.ignoreUntil ?? null, times: details.ignoreCount ?? null },
      days: Array.isArray(series) ? series.map(([at, count]) => ({ at: at * 1000, count })) : null,
    };
  }

  const pathOf = (address) => {
    try { const url = new URL(address, 'https://page.invalid'); return url.hostname === 'page.invalid' ? url.pathname : `${url.host}${url.pathname}`; } catch { return ''; }
  };
  function crumbOf(raw, at) {
    const data = raw.data ?? {}, category = raw.category ?? '';
    const gap = Date.parse(at ?? '') - Date.parse(raw.timestamp ?? '');
    const seconds = Number.isNaN(gap) ? null : Math.max(0, gap / 1000);
    if (raw.type === 'http' || ['xhr', 'fetch', 'http'].includes(category)) return { kind: 'call', title: [data.method, pathOf(data.url ?? '')].filter(Boolean).join(' ') || category, text: String(data.status_code ?? data.reason ?? ''), seconds };
    if (raw.type === 'navigation' || category === 'navigation') return { kind: 'page', title: pathOf(data.to ?? '') || raw.message || category, text: data.from ? pathOf(data.from) : '', seconds };
    const kind = category.startsWith('ui.') || raw.type === 'user' ? 'click' : ['query', 'sql'].some((word) => category.includes(word)) ? 'data' : raw.level === 'error' ? 'error' : 'log';
    return { kind, title: raw.message || category || raw.type || '', text: raw.message ? category : '', seconds };
  }
  function eventOf(raw) {
    const entry = (type) => raw.entries?.find((each) => each.type === type)?.data;
    const tag = (key) => raw.tags?.find((each) => each.key === key)?.value ?? '';
    const named = (context) => [context?.name, context?.version].filter(Boolean).join(' ');
    const exception = entry('exception')?.values?.at(-1);
    const thread = entry('threads')?.values;
    const trace = exception?.stacktrace ?? (thread?.find((each) => each.crashed) ?? thread?.[0])?.stacktrace ?? entry('stacktrace');
    const at = raw.dateCreated ?? raw.dateReceived ?? null;
    const user = raw.user ?? {};
    return {
      at, type: exception?.type ?? raw.metadata?.type ?? '', message: exception?.value ?? raw.metadata?.value ?? entry('message')?.formatted ?? raw.message ?? '',
      browser: named(raw.contexts?.browser) || tag('browser'), system: named(raw.contexts?.os) || named(raw.contexts?.client_os) || tag('os'), runtime: named(raw.contexts?.runtime) || tag('runtime'),
      release: raw.release?.shortVersion || raw.release?.version || tag('release'), environment: tag('environment'),
      person: String(user.id || user.username || user.email || user.ip_address || ''), page: pathOf(tag('url')) || tag('transaction'),
      frames: (trace?.frames ?? []).map((frame) => ({
        file: frame.filename || frame.module || frame.absPath || '', line: frame.lineNo ?? null, name: frame.function || '', own: frame.inApp === true,
        code: frame.context?.find(([number]) => number === frame.lineNo)?.[1] ?? '',
      })).reverse(),
      crumbs: (entry('breadcrumbs')?.values ?? []).slice(-8).map((each) => crumbOf(each, at)),
    };
  }
  const noteOf = (raw) => ({ id: String(raw.id), author: raw.user?.name || raw.user?.email || raw.sentry_app?.name || 'Sentry', at: raw.dateCreated ?? null, text: raw.data?.text ?? '' });

  function queryOf(status, { mine, text }, ...more) {
    const words = text.replace(/\s+/g, ' ').trim();
    return [STATUSES[status], mine && 'assigned:me', ...more, SHORT_ID.test(words) ? `issue:${words}` : words].filter(Boolean).join(' ');
  }
  const scopeOf = (filter) => [['project', filter.project || '-1'], ['environment', filter.environment || null]];
  function hitsOf(headers) {
    const raw = headers.get('X-Hits'), most = headers.get('X-Max-Hits');
    if (raw === null || raw === '' || !Number.isFinite(Number(raw))) return null;
    return { number: Number(raw), more: !!most && Number(raw) >= Number(most) };
  }
  const count = (query, filter, signal) => inOrganization('issues/', { signal, query: [['query', query], ...scopeOf(filter), ['limit', '1'], ['collapse', 'stats']] }).then(({ headers }) => hitsOf(headers));

  async function change(issue, body) {
    const { status } = await inOrganization('issues/', { method: 'PUT', query: [['id', issue.id], ['project', issue.project.id]], body });
    if (status === 204) throw fail('unchanged');
  }
  const IGNORES = { forever: {}, day: { ignoreDuration: DAY_MINUTES }, count: { ignoreCount: 100 } };

  return {
    limit: PAGE,
    open(environment) {
      region = null;
      pausedUntil = 0;
      keys = null;
      const token = String(environment.SENTRY_TOKEN ?? '').trim();
      if (!token || /[^\x21-\x7e]/.test(token)) throw fail('refused');
      keys = { slug: slugOf(environment.SENTRY_ORG), token };
    },
    close() { keys = null; region = null; },
    async setup() {
      await home();
      const [projects, environments, members, me] = await Promise.all([
        inOrganization('projects/').then(({ value }) => value.map((each) => ({ id: String(each.id), slug: each.slug })).sort((a, b) => a.slug.localeCompare(b.slug))),
        optional(inOrganization('environments/').then(({ value }) => value.map((each) => each.name).filter(Boolean)), []),
        optional(inOrganization('members/').then(({ value }) => value.filter((each) => each.user?.id && !each.pending).map((each) => ({ key: `user:${each.user.id}`, name: each.name || each.user.name || each.email }))), []),
        optional(ask(HOME, '').then(({ value }) => (value?.user?.id && value.user.kind !== 'service_account' ? `user:${value.user.id}` : null)), null),
      ]);
      return { projects, environments, members, me };
    },
    async list(filter, signal) {
      const others = Object.keys(STATUSES).filter((each) => each !== filter.status);
      const sort = SORTS.includes(filter.sort) ? filter.sort : 'date';
      const [page, ...counted] = await Promise.all([
        inOrganization('issues/', { signal, query: [['query', queryOf(filter.status, filter)], ...scopeOf(filter), ['sort', sort], ['limit', String(PAGE)], ['groupStatsPeriod', '14d']] }),
        ...others.map((status) => count(queryOf(status, filter), filter, signal)),
      ]);
      const hits = { [filter.status]: hitsOf(page.headers), ...Object.fromEntries(others.map((status, index) => [status, counted[index]])) };
      return { issues: page.value.map(issueOf), hits };
    },
    async figures(filter, signal) {
      const everyone = { ...filter, mine: false, text: '' };
      const [fresh, mine, received] = await Promise.all([
        count(queryOf('open', everyone, 'firstSeen:-24h'), filter, signal),
        filter.me ? optional(count(queryOf('open', { ...everyone, mine: true }), filter, signal), null) : null,
        filter.environment ? null : optional(inOrganization('stats_v2/', { signal, query: [['statsPeriod', '2d'], ['interval', '1h'], ['groupBy', 'outcome'], ['field', 'sum(quantity)'], ['category', 'error'], ['outcome', 'accepted'], ['project', filter.project || '-1']] }).then(({ value }) => {
          if (!Array.isArray(value?.intervals) || value.intervals.length < 48) return null;
          const series = value.groups?.[0]?.series?.['sum(quantity)'] ?? value.intervals.map(() => 0);
          const sum = (values) => values.reduce((total, each) => total + each, 0);
          return { now: sum(series.slice(-24)), before: sum(series.slice(-48, -24)) };
        }), null),
      ]);
      return { fresh, mine, received };
    },
    async issue(id) { return issueOf((await inOrganization(`issues/${encodeURIComponent(id)}/`, { query: [['collapse', 'stats'], ['collapse', 'release'], ['collapse', 'tags']] })).value); },
    async latest(id, environment) {
      try { return eventOf((await inOrganization(`issues/${encodeURIComponent(id)}/events/latest/`, { query: [['collapse', 'adjacentEvents'], ['environment', environment || null]] })).value); } catch (error) {
        if (error.code === 'missing') return null;
        throw error;
      }
    },
    async notes(id) { return (await inOrganization(`issues/${encodeURIComponent(id)}/comments/`)).value.map(noteOf).reverse(); },
    resolve: (issue, when) => change(issue, { status: 'resolved', statusDetails: when === 'next' ? { inNextRelease: true } : {} }),
    ignore: (issue, until) => change(issue, { status: 'ignored', statusDetails: IGNORES[until] ?? {}, substatus: until === 'forever' ? 'archived_forever' : 'archived_until_condition_met' }),
    reopen: (issue) => change(issue, { status: 'unresolved' }),
    assign: (issue, actor) => change(issue, { assignedTo: actor }),
    prioritize: (issue, priority) => change(issue, { priority }),
    note: (issue, text) => inOrganization(`issues/${encodeURIComponent(issue.id)}/comments/`, { method: 'POST', body: { text } }),
  };
})();
