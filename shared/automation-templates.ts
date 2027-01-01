// The automations offered to start from (the Automations page): what does not depend on the language. Their words are in
// src/i18n, which puts both together: the page and the window read the same list.

export const TEMPLATE_CATEGORIES = ['watch', 'code', 'security', 'team', 'product'] as const;
export type TemplateCategory = (typeof TEMPLATE_CATEGORIES)[number];

/** `logo`: of the tool it works with, '' for none. `cron`: '' when it starts from a webhook. `place`: where its runs work, '' for the folder itself. */
const TEMPLATES = {
  errors: { category: 'watch', logo: 'sentry', cron: '0 8 * * 1-5', place: 'worktree' },
  checks: { category: 'code', logo: 'github', cron: '', place: 'worktree' },
  review: { category: 'code', logo: 'github', cron: '', place: 'worktree' },
  packages: { category: 'code', logo: 'npm', cron: '0 10 * * 1', place: 'worktree' },
  vulnerabilities: { category: 'security', logo: '', cron: '0 3 * * *', place: 'worktree' },
  tickets: { category: 'team', logo: 'linear', cron: '', place: '' },
  week: { category: 'team', logo: 'slack', cron: '0 17 * * 5', place: '' },
  notes: { category: 'product', logo: 'github', cron: '0 15 * * 4', place: '' },
  flaky: { category: 'code', logo: '', cron: '0 2 * * 1-5', place: 'worktree' },
  docs: { category: 'product', logo: '', cron: '0 9 * * 3', place: 'worktree' },
  translations: { category: 'product', logo: '', cron: '0 7 * * 1-5', place: 'worktree' },
  secrets: { category: 'security', logo: '', cron: '0 4 * * *', place: '' },
  stalled: { category: 'team', logo: 'github', cron: '0 10 * * 1-5', place: '' },
  deploy: { category: 'watch', logo: '', cron: '', place: '' },
} as const satisfies Record<string, { category: TemplateCategory; logo: string; cron: string; place: 'worktree' | '' }>;

type TemplateId = keyof typeof TEMPLATES;

/** `when`: what calls its webhook, '' for one on a schedule. `needs`: the tool it cannot do without, '' for none. */
interface TemplateWords { name: string; about: string; when: string; needs: string; prompt: string }

export type AutomationTemplate = TemplateWords & { id: string; category: string; logo: string; cron: string; place: string };

/** The templates in their order, with their words in one language. */
export const automationTemplates = (words: Record<TemplateId, TemplateWords>): AutomationTemplate[] =>
  (Object.keys(TEMPLATES) as TemplateId[]).map((id) => ({ id, ...TEMPLATES[id], ...words[id] }));
