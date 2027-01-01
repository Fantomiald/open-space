import { DEFAULT_TEAM, type TeamInput } from '../../shared/teams.ts';
import type { PipelineTemplate, PipelineTemplateStep } from '../../shared/pipeline-templates.ts';

const listed = (ids: string) => ids.split(' ').filter(Boolean);

/** A pipeline ready to be created from a template. Its lead and its steps follow the default agent. */
export function teamOfTemplate(template: PipelineTemplate, steps: readonly PipelineTemplateStep[], leadName: string, base: Pick<TeamInput, 'cwd' | 'permissionMode'>): TeamInput {
  const own = steps.filter((step) => step.template === template.id);
  const places = new Map(own.map((step, at) => [step.id, `m${at + 1}`]));
  const placed = (ids: string) => listed(ids).flatMap((id) => places.get(id) ?? []);
  return {
    ...DEFAULT_TEAM, name: template.name, note: template.about.slice(0, 120), cwd: base.cwd, permissionMode: base.permissionMode,
    lead: { ...DEFAULT_TEAM.lead, name: leadName, prompt: template.lead },
    members: own.map((step) => {
      const afterKo = placed(step.ko);
      return {
        id: places.get(step.id)!, name: step.name, job: step.job, command: '', prompt: step.prompt, model: '', effort: '' as const, after: placed(step.after), finish: 'verdict' as const,
        ...(afterKo.length ? { afterKo } : {}), ...(step.go ? { wait: { kind: 'you' as const, label: step.go } } : {}),
      };
    }),
  };
}
