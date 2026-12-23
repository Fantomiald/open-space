// The apps of the Mac the user agreed to for good, in a file of their own: no setting a session may change holds them.
import type { ComputerApp } from '../shared/computer.ts';
import { isJson } from './json.ts';
import { readStoredJson, writeWhole } from './stored-file.ts';

const isApp = (raw: unknown): raw is ComputerApp => isJson(raw) && typeof raw.bundleId === 'string' && !!raw.bundleId && typeof raw.name === 'string';

export class AgreedApps {
  private readonly file: string;
  private apps: ComputerApp[];

  constructor(file: string, log: (message: string) => void) {
    this.file = file;
    const raw = readStoredJson(file, Array.isArray, log) as unknown[] | undefined;
    this.apps = (raw ?? []).filter(isApp).map(({ bundleId, name }) => ({ bundleId, name }));
  }

  list(): ComputerApp[] {
    return [...this.apps];
  }

  /** Under the name its card gave: another app that takes the same identifier later changes that name, and is asked about. */
  has({ bundleId, name }: ComputerApp): boolean {
    return this.apps.some((each) => each.bundleId === bundleId && each.name === name);
  }

  add({ bundleId, name }: ComputerApp): void {
    this.save([...this.apps.filter((each) => each.bundleId !== bundleId), { bundleId, name }]);
  }

  remove(bundleId: string): void {
    this.save(this.apps.filter((each) => each.bundleId !== bundleId));
  }

  private save(apps: ComputerApp[]): void {
    writeWhole(this.file, JSON.stringify(apps));
    this.apps = apps;
  }
}
