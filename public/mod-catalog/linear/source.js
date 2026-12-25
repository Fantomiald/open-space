const source = (() => {
  const ADDRESS = 'https://api.linear.app/graphql';
  const TIMEOUT = 20000, DAY = 24 * 3600e3;
  const TICKETS = 100, MOVES = 100, PEOPLE = 200;
  const LEVELS = ['none', 'urgent', 'high', 'normal', 'low'];
  const PRIORITIES = ['No priority', 'Urgent', 'High', 'Medium', 'Low'];
  const DONE = ['completed', 'canceled', 'duplicate'];
  const ORDER = ['triage', 'backlog', 'unstarted', 'started', ...DONE];
  const SCALES = { exponential: [1, 2, 4, 8, 16, 32, 64], fibonacci: [1, 2, 3, 5, 8, 13, 21], linear: [1, 2, 3, 4, 5, 6, 7], tShirt: [1, 2, 3, 5, 8, 13, 21] };
  const SHIRTS = { 0: '0', 1: 'XS', 2: 'S', 3: 'M', 5: 'L', 8: 'XL', 13: 'XXL', 21: 'XXXL' };
  const SHORT_SCALE = 5;

  const TICKET = `fragment Ticket on Issue {
    id identifier title url priority priorityLabel estimate
    state { id name type position }
    assignee { id name isMe }
    team { id name issueEstimationType }
    labels(first: 20) { nodes { id name } }
  }`;
  const LIST = `query Tickets($filter: IssueFilter, $first: Int) {
    issues(filter: $filter, first: $first, orderBy: updatedAt) { nodes { ...Ticket } pageInfo { hasNextPage } }
  } ${TICKET}`;
  const SCALE = 'issueEstimationType issueEstimationAllowZero issueEstimationExtended';
  const READ = `query Ticket($id: String!, $moves: Int, $people: Int) {
    issue(id: $id) {
      ...Ticket description dueDate project { id name } cycle { id number name } attachments(first: 50) { nodes { title url } }
      comments(first: 50) { nodes { id body createdAt user { name } botActor { name } } }
      team {
        ${SCALE} inheritIssueEstimation parent { ${SCALE} }
        states(first: $moves) { nodes { id name type position } }
        projects(first: 100) { nodes { id name } }
        cycles(first: 20, filter: { isPast: { eq: false } }) { nodes { id number name } }
        members(first: $people) { nodes { id name active } }
      }
    }
  } ${TICKET}`;
  const LABELS = `query Labels($team: ID!) {
    issueLabels(first: 250, filter: { or: [{ team: { id: { eq: $team } } }, { team: { null: true } }] }) { nodes { id name isGroup } }
  }`;
  const STATES = 'query States($team: String!, $moves: Int) { team(id: $team) { states(first: $moves) { nodes { id name type position } } } }';
  const TEAMS = 'query Teams { teams(first: 100) { nodes { id name key } } }';
  const UPDATE = 'mutation Update($id: String!, $input: IssueUpdateInput!) { issueUpdate(id: $id, input: $input) { success } }';
  const COMMENT = 'mutation Comment($input: CommentCreateInput!) { commentCreate(input: $input) { success } }';
  const LINK = 'mutation Link($id: String!, $url: String!) { attachmentLinkURL(issueId: $id, url: $url) { success } }';
  const CREATE = 'mutation Create($input: IssueCreateInput!) { issueCreate(input: $input) { success issue { id } } }';
  const VIEWER = 'query Viewer { viewer { id } }';

  let key = '';
  const failed = (reason, message) => Object.assign(new Error(message), { reason });

  async function ask(query, variables = {}) {
    let answer, body = null;
    try {
      answer = await fetch(ADDRESS, { method: 'POST', headers: { 'Content-Type': 'application/json', Authorization: key }, body: JSON.stringify({ query, variables }), signal: AbortSignal.timeout(TIMEOUT), referrerPolicy: 'no-referrer' });
    } catch { throw failed('failed', ''); }
    try { body = await answer.json(); } catch { body = null; }
    const error = body?.errors?.[0];
    if (answer.status === 401 || error?.extensions?.code === 'AUTHENTICATION_ERROR') throw failed('disconnected', '');
    if (error) throw failed('failed', String(error.extensions?.userPresentableMessage ?? error.message ?? '').slice(0, 240));
    if (!answer.ok || !body?.data) throw failed('failed', '');
    return body.data;
  }
  async function write(query, variables) {
    const data = await ask(query, variables);
    const [result] = Object.values(data);
    if (!result?.success) throw failed('failed', '');
    return result;
  }

  const plain = (text) => text.replace(/\r\n?/g, '\n').replace(/<!--[\s\S]*?-->/g, '').replace(/!\[([^\]]*)\]\([^)]*\)/g, '$1').replace(/\[([^\]]+)\]\([^)]*\)/g, '$1')
    .replace(/<\/?[a-z][^>\n]*>/gi, '').replace(/^#{1,6}\s+/gm, '').replace(/^```.*$/gm, '').replace(/(\*\*|__)(.+?)\1/g, '$2').replace(/`([^`\n]+)`/g, '$1').replace(/\n{3,}/g, '\n\n').trim();
  const byOrder = (a, b) => ORDER.indexOf(a.type) - ORDER.indexOf(b.type) || a.position - b.position;
  const statusOf = ({ id, name, type, position }) => ({ id, name, category: DONE.includes(type) ? 'done' : type === 'started' ? 'doing' : 'todo', order: ORDER.indexOf(type) * 1e6 + position });
  const movesOf = (states) => [...states.nodes].sort(byOrder).map((state) => ({ id: state.id, name: state.name, status: statusOf(state) }));
  const pointLabel = (type, value) => type === 'tShirt' ? SHIRTS[value] ?? String(value) : null;
  const ticketOf = (issue) => ({
    id: issue.id, key: issue.identifier, title: issue.title, url: issue.url, status: statusOf(issue.state),
    priority: { id: String(issue.priority), name: issue.priorityLabel, level: LEVELS[issue.priority] ?? 'none' },
    person: issue.assignee && { id: issue.assignee.id, name: issue.assignee.name, me: issue.assignee.isMe },
    labels: issue.labels.nodes.map(({ id, name }) => ({ id, name })), points: issue.estimate, pointLabel: issue.estimate === null ? null : pointLabel(issue.team.issueEstimationType, issue.estimate),
    kind: null, place: { id: issue.team.id, name: issue.team.name },
  });
  function estimatingOf(team) {
    const { issueEstimationType: type, issueEstimationAllowZero: zero, issueEstimationExtended: extended } = team.inheritIssueEstimation && team.parent ? team.parent : team;
    const scale = SCALES[type];
    if (!scale) return null;
    return { options: [...(zero ? [0] : []), ...(extended ? scale : scale.slice(0, SHORT_SCALE))].map((value) => ({ value, label: pointLabel(type, value) })) };
  }
  const cycleOf = ({ id, number, name }) => ({ id, name: name || `Cycle ${number}` });
  function fieldsOf(issue) {
    const choice = (id, name, current, options) => ({ id, name, kind: 'choice', value: current?.id ?? null, required: false, options: current && !options.some((option) => option.id === current.id) ? [current, ...options] : options });
    return [
      { id: 'links', name: 'Links', kind: 'links', value: issue.attachments.nodes.map(({ title, url }) => ({ title, url })), required: false },
      { id: 'dueDate', name: 'Due date', kind: 'date', value: issue.dueDate, required: false },
      choice('project', 'Project', issue.project, issue.team.projects.nodes),
      choice('cycle', 'Cycle', issue.cycle && cycleOf(issue.cycle), issue.team.cycles.nodes.map(cycleOf)),
    ];
  }
  const INPUTS = { dueDate: 'dueDate', project: 'projectId', cycle: 'cycleId' };
  function filterOf(mine, query) {
    const asked = query.trim(), named = /^([a-z][a-z0-9]*)-(\d{1,9})$/i.exec(asked);
    if (named) return { team: { key: { eqIgnoreCase: named[1] } }, number: { eq: Number(named[2]) } };
    const since = (days) => ({ updatedAt: { gte: new Date(Date.now() - days * DAY).toISOString() } });
    const filters = mine
      ? [{ assignee: { isMe: { eq: true } } }, { or: [{ state: { type: { nin: DONE } } }, since(14)] }]
      : [since(asked ? 365 : 30)];
    if (asked) filters.push({ title: { containsIgnoreCase: asked } });
    return { and: filters };
  }
  const update = (ticket, input) => write(UPDATE, { id: ticket.id, input });

  const direct = {
    async connect() { key = (await OpenSpace.env()).LINEAR_KEY?.trim() ?? ''; },
    async list({ mine, query }) {
      const { issues } = await ask(LIST, { filter: filterOf(mine, query), first: TICKETS });
      return { tickets: issues.nodes.map(ticketOf), more: issues.pageInfo.hasNextPage };
    },
    async read(id) {
      const { issue } = await ask(READ, { id, moves: MOVES, people: PEOPLE });
      const { issueLabels } = await ask(LABELS, { team: issue.team.id });
      return {
        ...ticketOf(issue), text: plain(issue.description ?? ''),
        moves: movesOf(issue.team.states).filter((move) => move.id !== issue.state.id),
        comments: issue.comments.nodes.map((comment) => ({ id: comment.id, author: comment.user?.name ?? comment.botActor?.name ?? 'Linear', at: comment.createdAt, text: plain(comment.body) })).sort((a, b) => a.at.localeCompare(b.at)),
        people: issue.team.members.nodes.filter((member) => member.active).map(({ id: person, name }) => ({ id: person, name })),
        priorities: PRIORITIES.map((name, level) => ({ id: String(level), name, level: LEVELS[level] })),
        labelling: { options: issueLabels.nodes.filter((label) => !label.isGroup).map(({ id: label, name }) => ({ id: label, name })) },
        estimating: estimatingOf(issue.team), fields: fieldsOf(issue),
      };
    },
    async moves(ticket) {
      const { team } = await ask(STATES, { team: ticket.place.id, moves: MOVES });
      return movesOf(team.states).filter((move) => move.id !== ticket.status.id);
    },
    move: (ticket, stateId) => update(ticket, { stateId }),
    set: (ticket, field, value) => field === 'links' ? write(LINK, { id: ticket.id, url: value }) : update(ticket, { [INPUTS[field]]: value }),
    assign: (ticket, assigneeId) => update(ticket, { assigneeId }),
    prioritize: (ticket, priority) => update(ticket, { priority: Number(priority) }),
    label: (ticket, label, on) => update(ticket, on ? { addedLabelIds: [label] } : { removedLabelIds: [label] }),
    estimate: (ticket, estimate) => update(ticket, { estimate }),
    comment: (ticket, body) => write(COMMENT, { input: { issueId: ticket.id, body } }),
    async places() { return (await ask(TEAMS)).teams.nodes; },
    async kinds() { return []; },
    async create({ place, title, text }) {
      const { viewer } = await ask(VIEWER);
      const { issue } = await write(CREATE, { input: { teamId: place, title, assigneeId: viewer.id, ...(text ? { description: text } : {}) } });
      return { id: issue.id, assigned: true };
    },
  };
  const account = {
    async connect() {},
    list: ({ mine, query }) => OpenSpace.call('tickets', { mine, query }),
    read: (id) => OpenSpace.call('ticket', { key: id }),
    moves: (ticket) => OpenSpace.call('moves', { key: ticket.id }),
    move: (ticket, move) => OpenSpace.call('move', { key: ticket.id, move }),
    set: (ticket, field, value) => OpenSpace.call('set', { key: ticket.id, field, value }),
    assign: (ticket, person) => OpenSpace.call('assign', { key: ticket.id, person }),
    prioritize: (ticket, priority) => OpenSpace.call('prioritize', { key: ticket.id, priority }),
    label: (ticket, label, on) => OpenSpace.call('label', { key: ticket.id, label, on }),
    estimate: (ticket, points) => OpenSpace.call('estimate', { key: ticket.id, points }),
    comment: (ticket, text) => OpenSpace.call('comment', { key: ticket.id, text }),
    places: () => OpenSpace.call('projects'),
    kinds: async () => [],
    create: ({ place, title, text }) => OpenSpace.call('create', { project: place, title, text }),
  };
  let used = direct;
  const through = (name) => (...given) => used[name](...given);
  return {
    name: 'Linear',
    connect(connection) { used = connection?.through === 'account' ? account : direct; return used.connect(); },
    ...Object.fromEntries(Object.keys(account).filter((name) => name !== 'connect').map((name) => [name, through(name)])),
  };
})();
