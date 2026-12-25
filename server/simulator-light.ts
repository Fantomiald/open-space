// The light picture of a simulator, for a page that watches from far (a linked phone): serve-sim's bitrate holds for its
// whole process, so a second one, capped, runs only while such a page watches.
import type { SimulatorHost } from './simulators.ts';

/** how long it stays once nobody watches: a page that comes back does not wait for it again */
const LINGER_MS = 10_000;

export class LightHost {
  private address: Promise<string> | null = null;
  private watching = 0;
  private end: NodeJS.Timeout | undefined;
  private readonly host: SimulatorHost;

  constructor(host: SimulatorHost) { this.host = host; }

  /** Its address while the page watches, and what to call once it no longer does. */
  enter(): { address: Promise<string>; leave: () => void } {
    clearTimeout(this.end);
    this.watching++;
    if (!this.address) {
      const address: Promise<string> = this.host.start(() => { if (this.address === address) this.address = null; });
      address.catch(() => { if (this.address === address) this.address = null; });
      this.address = address;
    }
    let inside = true;
    return {
      address: this.address,
      leave: () => {
        if (!inside) return;
        inside = false;
        if (--this.watching) return;
        this.end = setTimeout(() => this.stop(), LINGER_MS);
        this.end.unref();
      },
    };
  }

  stop() {
    clearTimeout(this.end);
    if (!this.address) return;
    this.address = null;
    this.host.stop();
  }
}

/** how long a page may be late for, out of the last while, before it is given the light picture */
const LATE_MS = 1500;
const WINDOW_MS = 10_000;

/** Whether a page falls behind: told when its video stops and goes on again, true once it waited too much lately. */
export function lateness(now: () => number): { stopped(): void; resumed(): boolean } {
  let from = 0, since = 0, late = 0;
  return {
    stopped: () => {
      since = now();
      if (since - from > WINDOW_MS) { from = since; late = 0; }
    },
    resumed: () => { late += now() - since; return late >= LATE_MS; },
  };
}
