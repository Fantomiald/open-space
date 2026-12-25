// Keeps a Mac awake with its lid closed while a session works. Only root may turn that sleep off (pmset disablesleep), so
// the user types their password once, in macOS's own dialog: it writes a sudo rule for these exact commands and nothing else,
// removed with the setting. A small process of its own holds it, and gives the sleep back whatever ends Atrium.
import { execFile, spawn } from 'node:child_process';
import { existsSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';

const RULE_FILE = '/private/etc/sudoers.d/atrium-lid';
const PMSET = '/usr/bin/pmset';
const REMOVE = ['/bin/rm', '-f', RULE_FILE];
const sleepOff = (off: boolean) => [PMSET, '-a', 'disablesleep', off ? '1' : '0'];
const LOW_BATTERY = 20;
const LOOK_EVERY_MS = 60_000;

export const lidRule = (uid: number): string => `#${uid} ALL=(root) NOPASSWD: ${[sleepOff(true), sleepOff(false), REMOVE].map((command) => command.join(' ')).join(', ')}`;

const install = (rule: string) => `/bin/mkdir -p /private/etc/sudoers.d && t=$(/usr/bin/mktemp) && printf '%s\\n' '${rule}' > "$t" && /usr/sbin/visudo -cf "$t" && /usr/bin/install -o root -g wheel -m 0440 "$t" ${RULE_FILE}; s=$?; /bin/rm -f "$t"; exit $s`;
const ASK = 'on run argv\ndo shell script (item 1 of argv) with prompt (item 2 of argv) with administrator privileges\nend run';
/** Lasts as long as its input stays open: until `release`, or the end of Atrium however it comes. */
export const holdScript = (sudo: string): string => `trap '' HUP INT TERM; ${sudo} ${sleepOff(true).join(' ')} || { rm -f "$1"; exit 1; }; cat > /dev/null; ${sudo} ${sleepOff(false).join(' ')} && rm -f "$1"`;

export interface Hold { release: () => void; ended: Promise<void> }
export interface LidSystem {
  allowed: () => boolean;
  ask: (prompt: string) => Promise<boolean>;
  forget: () => Promise<void>;
  /** gives back a sleep that a power cut left off */
  recover: () => Promise<void>;
  hold: () => Hold;
  /** `pmset -g` and `pmset -g batt` */
  read: () => Promise<{ power: string; battery: string }>;
}

const run = (command: string, args: string[]) => new Promise<{ ok: boolean; out: string }>((resolve) => {
  execFile(command, args, (error, stdout) => { resolve({ ok: !error, out: stdout }); });
});

export function startHold(mark: string, sudo = '/usr/bin/sudo -n'): Hold {
  writeFileSync(mark, '');
  const child = spawn('/bin/sh', ['-c', holdScript(sudo), 'atrium-lid', mark], { detached: true, stdio: ['pipe', 'ignore', 'ignore'], env: { PATH: '/usr/bin:/bin' } });
  child.stdin.on('error', () => {});
  const ended = new Promise<void>((resolve) => { child.once('exit', () => { resolve(); }); child.once('error', () => { resolve(); }); });
  return { release: () => { child.stdin.end(); }, ended };
}

export function macLid(dataDir: string): LidSystem {
  const mark = path.join(dataDir, 'lid-held');
  const allowed = () => existsSync(RULE_FILE);
  return {
    allowed,
    ask: async (prompt) => (await run('/usr/bin/osascript', ['-e', ASK, install(lidRule(process.getuid!())), prompt])).ok,
    forget: async () => { if (allowed()) await run('/usr/bin/sudo', ['-n', ...REMOVE]); },
    recover: async () => {
      if (existsSync(mark) && allowed() && (await run('/usr/bin/sudo', ['-n', ...sleepOff(false)])).ok) rmSync(mark, { force: true });
    },
    hold: () => startHold(mark),
    read: async () => ({ power: (await run(PMSET, ['-g'])).out, battery: (await run(PMSET, ['-g', 'batt'])).out }),
  };
}

export const sleepIsOff = (power: string): boolean => /^\s*SleepDisabled\s+1\b/m.test(power);
export const batteryIsLow = (battery: string): boolean => battery.includes("'Battery Power'") && Number(/(\d+)%/.exec(battery)?.[1] ?? 100) < LOW_BATTERY;

export class Lid {
  private readonly system: LidSystem | null;
  private readonly now: () => number;
  private held: Hold | null = null;
  private lookedAt = Number.NEGATIVE_INFINITY;
  private wanted = false;
  private turn: Promise<void>;

  constructor(system: LidSystem | null, now: () => number = Date.now) {
    this.system = system;
    this.now = now;
    this.turn = system?.recover() ?? Promise.resolve();
  }

  /** Whether the user let Atrium do it: asks for their password when not yet. */
  async allow(prompt: string): Promise<boolean> {
    return !!this.system && (this.system.allowed() || await this.system.ask(prompt));
  }

  async forget(): Promise<void> {
    await this.keep(false);
    await this.system?.forget();
  }

  /** Called again and again: looks at the battery and at who else holds the sleep once a minute. */
  keep(on: boolean): Promise<void> {
    if (!this.system || (on === this.wanted && (!on || this.now() - this.lookedAt < LOOK_EVERY_MS))) return this.turn;
    this.wanted = on;
    this.lookedAt = this.now();
    this.turn = this.turn.then(() => this.settle());
    return this.turn;
  }

  private async settle() {
    const system = this.system!;
    if (!this.wanted || !system.allowed()) { await this.release(); return; }
    const { power, battery } = await system.read();
    if (!this.wanted || batteryIsLow(battery)) { await this.release(); return; }
    // off already: held here, or by another app whose hold is left alone
    if (sleepIsOff(power)) return;
    await this.release();
    const hold = system.hold();
    this.held = hold;
    void hold.ended.then(() => { if (this.held === hold) this.held = null; });
  }

  private async release() {
    const hold = this.held;
    if (!hold) return;
    hold.release();
    await hold.ended;
  }
}
