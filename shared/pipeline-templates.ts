// The pipelines offered to start from (the Pipelines page): who works after whom, which does not depend on the language.
// Their words are in src/i18n, which puts both together: the page and the window read the same lists.

export const PIPELINE_CATEGORIES = ['code', 'product', 'safety'] as const;
export type PipelineCategory = (typeof PIPELINE_CATEGORIES)[number];

/** `after`: who it waits for, none at the launch. `ko`: whose refusal comes back to it. `go`: it waits for the user's own go. */
interface Step { after: readonly string[]; ko?: readonly string[]; go?: true }

const TEMPLATES = {
  ticket: {
    category: 'code', steps: {
      plan: { after: [] },
      front: { after: ['plan'], ko: ['review', 'tests'] },
      back: { after: ['plan'], ko: ['review', 'tests'] },
      review: { after: ['front', 'back'] },
      tests: { after: ['review'] },
      deliver: { after: ['tests'], go: true },
    },
  },
  bugs: {
    category: 'code', steps: {
      reproduce: { after: [] },
      cause: { after: ['reproduce'] },
      fix: { after: ['cause'], ko: ['proof'] },
      proof: { after: ['fix'] },
      deliver: { after: ['proof'], go: true },
    },
  },
  mockup: {
    category: 'product', steps: {
      users: { after: [] },
      references: { after: [] },
      directions: { after: ['users', 'references'] },
      mockup: { after: ['directions'], ko: ['critique'], go: true },
      critique: { after: ['mockup'] },
    },
  },
  migration: {
    category: 'code', steps: {
      inventory: { after: [] },
      pilot: { after: ['inventory'], go: true },
      batchA: { after: ['pilot'], ko: ['review'] },
      batchB: { after: ['pilot'], ko: ['review'] },
      batchC: { after: ['pilot'], ko: ['review'] },
      review: { after: ['batchA', 'batchB', 'batchC'] },
      deliver: { after: ['review'], go: true },
    },
  },
  security: {
    category: 'safety', steps: {
      access: { after: [] },
      inputs: { after: [] },
      packages: { after: [] },
      counter: { after: ['access', 'inputs', 'packages'] },
      fix: { after: ['counter'], ko: ['proof'], go: true },
      proof: { after: ['fix'] },
    },
  },
  release: {
    category: 'safety', steps: {
      changes: { after: [] },
      checks: { after: ['changes'] },
      notes: { after: ['changes'] },
      paths: { after: ['changes'] },
      decision: { after: ['checks', 'notes', 'paths'] },
      publish: { after: ['decision'], go: true },
      watch: { after: ['publish'] },
    },
  },
  translation: {
    category: 'product', steps: {
      source: { after: [] },
      translator: { after: ['source'], ko: ['reader', 'screens'] },
      reader: { after: ['translator'] },
      screens: { after: ['reader'] },
      deliver: { after: ['screens'], go: true },
    },
  },
  research: {
    category: 'product', steps: {
      question: { after: [] },
      official: { after: ['question'] },
      field: { after: ['question'] },
      numbers: { after: ['question'] },
      check: { after: ['official', 'field', 'numbers'] },
      summary: { after: ['check'] },
    },
  },
} as const satisfies Record<string, { category: PipelineCategory; steps: Record<string, Step> }>;

type TemplateId = keyof typeof TEMPLATES;
interface StepWords { name: string; job: string; prompt: string; /** what the user checks before it starts, '' when it waits for no go */ go?: string }
/** `needs`: the tool it cannot do without, left out for none. */
export type PipelineWords = { [Id in TemplateId]: { name: string; about: string; task: string; needs?: string; lead: string; steps: Record<keyof (typeof TEMPLATES)[Id]['steps'], StepWords> } };

export interface PipelineTemplate { id: string; category: string; name: string; about: string; task: string; needs: string; lead: string }
/** `after` and `ko`: ids of steps, separated by a space. */
export interface PipelineTemplateStep { template: string; id: string; name: string; job: string; prompt: string; go: string; after: string; ko: string }

const ids = Object.keys(TEMPLATES) as TemplateId[];

/** The templates in their order, with their words in one language. */
export const pipelineTemplates = (words: PipelineWords): PipelineTemplate[] =>
  ids.map((id) => { const { name, about, task, needs = '', lead } = words[id]; return { id, category: TEMPLATES[id].category, name, about, task, needs, lead }; });

/** The steps of them all, each with its template. */
export const pipelineTemplateSteps = (words: PipelineWords): PipelineTemplateStep[] => ids.flatMap((template) => {
  const own = words[template].steps as Record<string, StepWords>;
  return Object.entries<Step>(TEMPLATES[template].steps).map(([id, step]) => ({
    template, id, name: own[id].name, job: own[id].job, prompt: own[id].prompt, go: step.go ? own[id].go ?? '' : '', after: step.after.join(' '), ko: (step.ko ?? []).join(' '),
  }));
});
