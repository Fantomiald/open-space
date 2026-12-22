import { readFileSync, renameSync, writeFileSync } from 'node:fs';
import { ABSENCE_MS, type Absence } from '../shared/absence.ts';
import { asJson, asNumber } from './json.ts';

const SAVE_EVERY_MS = 60_000;

export class AbsenceWatch {
  activeAt: number;
  absence: Absence | null = null;
  private savedAt = 0;
  private file: string;
  private log: (message: string, error?: unknown) => void;

  constructor(options: { file: string; log: (message: string, error?: unknown) => void; now?: number }) {
    this.file = options.file;
    this.log = options.log;
    this.activeAt = options.now ?? Date.now();
    try {
      const raw = asJson(JSON.parse(readFileSync(this.file, 'utf8')));
      const activeAt = asNumber(raw.activeAt);
      if (activeAt > 0) this.activeAt = Math.min(activeAt, this.activeAt);
      const absence = asJson(raw.absence);
      const from = asNumber(absence.from), to = asNumber(absence.to);
      if (from > 0 && to > from) this.absence = { from, to };
    } catch {}
  }

  active(now = Date.now()): Absence | null {
    const from = this.activeAt;
    this.activeAt = now;
    const back = now - from >= ABSENCE_MS;
    if (back) this.absence = { from, to: now };
    if (back || now - this.savedAt >= SAVE_EVERY_MS) this.save(now);
    return back ? this.absence : null;
  }

  save(now = Date.now()) {
    const temporary = `${this.file}.${process.pid}.tmp`;
    try {
      writeFileSync(temporary, JSON.stringify({ activeAt: this.activeAt, absence: this.absence }), { mode: 0o600 });
      renameSync(temporary, this.file);
      this.savedAt = now;
    } catch (error) { this.log('cannot save the last activity', error); }
  }
}
