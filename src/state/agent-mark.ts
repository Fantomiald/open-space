import { nameHue } from '../design/tag-colors.ts';

export const MARK_KINDS = ['lead', 'code', 'design', 'test', 'review', 'deploy', 'merge', 'health', 'write', 'data', 'store', 'research', 'translate', 'money', 'legal', 'plan', 'grow', 'agent'] as const;
export type MarkKind = (typeof MARK_KINDS)[number];

const WORDS: readonly (readonly [MarkKind, RegExp])[] = [
  ['lead', /\b(lead|chef|orchestr|coordin|manager)/],
  ['deploy', /\b(deploy|déploi|release|mep|ship|livr)/],
  ['merge', /\b(prs?|pull requests?|merge|git)\b/],
  ['test', /\b(qa|test|vérif|verif|check)/],
  ['review', /\b(review|relect|relecture|relire|relit|audit|critique)/],
  ['health', /\b(santé|sante|health|monitor|surveill|sentry|alert)/],
  ['design', /\b(design|maquette|ui|ux|visuel|figma|screenshot|capture)/],
  ['translate', /\b(i18n|tradu|translat|langue)/],
  ['code', /\b(code|dev|dév|front|back|api|bug|fix|implément|implement|build)/],
  ['store', /\b(aso|store|fiche|app store|play store|référenc|referenc|seo)/],
  ['money', /\b(pricing|prix|paywall|revenuecat|monéti|moneti|achat)/],
  ['legal', /\b(legal|légal|juridi|cgu|confidentialité|privacy)/],
  ['grow', /\b(marketing|growth|pub|ads|acquisition|réseaux|social)/],
  ['data', /\b(data|chiffres|analytics|posthog|stats|sql|tracking)/],
  ['research', /\b(recherche|research|veille|explor|search)/],
  ['write', /\b(copy|texte|écri|ecri|rédact|redact|writ|content|contenu|doc|post)/],
  ['plan', /\b(plan|bilan|ticket|spec|découp|decoup|produit|product)/],
];

export function markKind(...about: readonly (string | undefined)[]): MarkKind {
  for (const part of about) {
    const text = (part ?? '').toLowerCase().replace(/[/:_-]/g, ' ');
    const found = WORDS.find(([, pattern]) => pattern.test(text));
    if (found) return found[0];
  }
  return 'agent';
}

export const markHue = (name: string) => nameHue(name) % 6;

export const markSide = (name: string) => nameHue(`side ${name}`) % 4;
