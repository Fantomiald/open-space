window.accountSource = (() => {
  const PAGE = 50;
  let organization = null;
  const people = new Map();
  const ask = (operation, args = {}) => OpenSpace.call(operation, { organization, ...args }).catch((error) => { throw error.reason === 'failed' ? Object.assign(error, { code: 'told' }) : error; });
  const wanted = ({ status, project, sort, mine, text }) => ({ status, project, sort, mine, text });
  const change = (kind) => (issue, value) => ask('change', { id: issue.id, kind, value });
  return {
    limit: PAGE,
    open() { people.clear(); },
    close() { people.clear(); },
    async setup(last) {
      organization = last;
      const found = await ask('setup');
      organization = found.organization;
      return { ...found, environments: [], members: [] };
    },
    async list(filter) { return { issues: organization ? await ask('issues', wanted(filter)) : [], hits: {} }; },
    figures: (filter) => (organization ? ask('figures', { project: filter.project }) : Promise.resolve({ fresh: null, mine: null, received: null })),
    async issue(id) { return (await ask('issue', { id })).issue; },
    async latest(id) { return (await ask('issue', { id })).event; },
    notes: (id) => ask('notes', { id }),
    async members(project) {
      if (!people.has(project)) people.set(project, await ask('members', { project }));
      return people.get(project);
    },
    resolve: change('resolve'),
    ignore: change('ignore'),
    reopen: change('reopen'),
    assign: change('assign'),
    prioritize: change('prioritize'),
    note: (issue, text) => ask('note', { id: issue.id, text }),
  };
})();
