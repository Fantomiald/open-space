import { cleanLabel } from '../shared/tools.ts';
import { asArray, asJson, asString, type Json } from './json.ts';
import { rowsIn } from './tool-answers.ts';

type Call = (name: string, args: Json) => Promise<Json>;

const capital = (name: string) => name.charAt(0).toUpperCase() + name.slice(1);

const READS: Record<string, (call: Call) => Promise<string>> = {
  async atlassian(call) {
    const sites = rowsIn(await call('getAccessibleAtlassianResources', {}), (row) => !!asString(row.url));
    const site = sites.find((each) => asArray(each.products).some((product) => /jira/i.test(asString(asJson(product).id)))) ?? sites[0];
    return capital(new URL(asString(site?.url)).hostname.replace(/\.atlassian\.net$/, ''));
  },
  async linear(call) {
    const [issue] = rowsIn(await call('list_issues', { limit: 1 }), (row) => asString(row.url).startsWith('https://linear.app/'));
    return capital(new URL(asString(issue?.url)).pathname.split('/')[1] ?? '');
  },
  async sentry(call) {
    const organizations = rowsIn(await call('find_organizations', {}), (row) => !!asString(row.slug));
    return organizations.length === 1 ? asString(organizations[0].name) || capital(asString(organizations[0].slug)) : '';
  },
};

export async function nameOfAccount(tool: string | null, call: Call): Promise<string> {
  const read = tool && Object.hasOwn(READS, tool) ? READS[tool] : undefined;
  return read ? read(call).then(cleanLabel, () => '') : '';
}
