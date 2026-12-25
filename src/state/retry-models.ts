import type { ModelChoice } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';

export const modelName = ({ value, label }: Pick<ModelChoice, 'value' | 'label'>) => (value === 'default' ? t.session.models.default : label.replace(/\s*\(.*\)$/, ''));

const familyOf = (model: ModelChoice) => modelName(model).replace(/[\d.\s]+$/, '');

export function retryModels(models: readonly ModelChoice[], current: string): ModelChoice[] {
  const now = models.find((model) => model.value === current);
  const seen = new Set<string>();
  return models.filter((model) => {
    if (model.value === 'default' || seen.has(familyOf(model))) return false;
    seen.add(familyOf(model));
    return model.value !== current && (!now || modelName(model) !== modelName(now));
  });
}
