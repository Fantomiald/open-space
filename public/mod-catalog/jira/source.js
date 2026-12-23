const source = {
  name: 'Jira',
  people: new Map(),
  async connect() { this.people.clear(); },
  list: ({ mine, query }) => OpenSpace.call('tickets', { mine, query }),
  async read(id) {
    const place = id.split('-')[0];
    const [ticket, people] = await Promise.all([OpenSpace.call('ticket', { key: id }), this.assignable(id, place)]);
    return {
      ...ticket, people: ticket.can.assign ? people : null, priorities: ticket.priorities.length ? ticket.priorities : null,
      labelling: ticket.can.label ? { free: true } : null, estimating: ticket.can.estimate ? { free: true } : null,
    };
  },
  async assignable(id, place) {
    if (this.people.has(place)) return this.people.get(place);
    try {
      const people = await OpenSpace.call('people', { key: id });
      this.people.set(place, people);
      return people;
    } catch (error) {
      if (error.reason === 'disconnected') throw error;
      return [];
    }
  },
  moves: (ticket) => OpenSpace.call('moves', { key: ticket.id }),
  move: (ticket, move, set) => OpenSpace.call('move', { key: ticket.id, move, ...(set ? { set } : {}) }),
  set: (ticket, field, value) => OpenSpace.call('set', { key: ticket.id, field, value }),
  assign: (ticket, person) => OpenSpace.call('assign', { key: ticket.id, person }),
  prioritize: (ticket, priority) => OpenSpace.call('prioritize', { key: ticket.id, priority }),
  label: (ticket, label, on) => OpenSpace.call('label', { key: ticket.id, label, on }),
  estimate: (ticket, points) => OpenSpace.call('estimate', { key: ticket.id, points }),
  comment: (ticket, text) => OpenSpace.call('comment', { key: ticket.id, text }),
  places: () => OpenSpace.call('projects'),
  kinds: (project) => OpenSpace.call('kinds', { project }),
  needs: (project, kind) => (kind ? OpenSpace.call('needs', { project, kind }) : []),
  create: ({ place, kind, title, text, set }) => OpenSpace.call('create', { project: place, kind, title, text, set }),
};
