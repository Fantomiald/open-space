// The keys a trigger hands its runs and its script: those pasted in it (its shelf, server/vault.ts or key-file.ts) and the
// saved ones the user linked to it, read in the vault at each run. One name, one key: linking a saved one takes the place
// of the one pasted under that name, and the other way round. Only the page links a key (index.ts, linkTriggerKeys).
import type { KeyLink, SecretEntry } from '../shared/secrets.ts';
import type { Trigger } from '../shared/triggers.ts';
import { st } from './i18n/index.ts';
import type { KeyShelf, Vault } from './vault.ts';
import { projectOf } from './worktrees.ts';

/** What the keys of a trigger depend on: its folder, else its script's when it launches a pipeline. */
type Owner = Pick<Trigger, 'id' | 'name' | 'cwd' | 'script'>;

export class TriggerKeys {
  private readonly shelf: KeyShelf;
  private readonly vault: Vault | null;

  constructor(shelf: KeyShelf, vault: Vault | null) {
    this.shelf = shelf;
    this.vault = vault;
  }

  /** The names of a trigger's keys, linked ones included. */
  names(id: string): string[] { return [...new Set([...this.shelf.names(id), ...(this.vault?.linkedNames()[id] ?? [])])]; }

  /**
   * The keys a run gets (`only`: those its script names). Throws, naming them, when one linked cannot be given: a run
   * never starts without a key the user chose for it.
   */
  forRun(trigger: Owner, only?: readonly string[]): SecretEntry[] {
    const wanted = (each: { name: string }) => !only || only.includes(each.name);
    const own = this.shelf.entries(trigger.id).filter(wanted);
    if (own.length) this.vault?.touchOwner({ kind: 'trigger', id: trigger.id }, trigger.name);
    if (!this.vault) return own;
    const project = this.project(trigger);
    const broken = this.vault.linksOf(trigger.id, project).filter((link) => link.problem && wanted(link));
    if (broken.length) throw new Error(st.triggers.linkedKeys(broken.map((link) => link.name)));
    const linked = this.vault.linkedEntries(trigger.id, project).filter(wanted);
    for (const { id } of linked) this.vault.touch(id, trigger.name);
    return [...own, ...linked.map(({ name, value }) => ({ name, value }))];
  }

  paste(id: string, entries: readonly SecretEntry[]) {
    for (const name of this.shelf.set(id, entries)) this.vault?.unlink(id, name);
  }

  link(trigger: Owner, keys: readonly string[]) {
    const project = this.project(trigger);
    for (const key of keys) {
      const name = this.vault?.link(trigger.id, key, project);
      if (name) this.shelf.drop(trigger.id, name);
    }
  }

  /** Forgets one of a trigger's keys, or all of them; a linked one stays saved. */
  drop(id: string, name?: string) {
    this.shelf.drop(id, name);
    this.vault?.unlink(id, name);
  }

  prune(kept: (id: string) => boolean) {
    for (const id of new Set([...Object.keys(this.shelf.all()), ...Object.keys(this.vault?.linkedNames() ?? {})])) if (!kept(id)) this.drop(id);
  }

  /** What the page shows of the keys of these triggers: names and scopes only. */
  shown(triggers: readonly Owner[]): { keys: Record<string, string[]>; links: Record<string, KeyLink[]>; projects: Record<string, string> } {
    const links: Record<string, KeyLink[]> = {}, projects: Record<string, string> = {};
    if (this.vault) for (const trigger of triggers) {
      const project = this.project(trigger);
      if (project) projects[trigger.id] = project;
      const linked = this.vault.linksOf(trigger.id, project);
      if (linked.length) links[trigger.id] = linked;
    }
    return { keys: this.shelf.all(), links, projects };
  }

  private project(trigger: Owner) {
    const folder = trigger.cwd || trigger.script?.cwd;
    return folder ? projectOf(folder) : '';
  }
}
