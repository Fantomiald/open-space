// A linked computer sends again what the link never saw taken (a connection lost after a message left): each message that
// acts carries a `mid`, applied once per device and answered {t:'took'}. Kept in memory only: a new run of the server has
// another hello.boot, and nothing is sent to it again.
import { isJson } from './json.ts';

/** how many mids are kept for each device */
const KEPT = 1000;
const UUID = /^[\da-f]{8}-[\da-f]{4}-[\da-f]{4}-[\da-f]{4}-[\da-f]{12}$/i;

export class Once {
  /** by device id, oldest first */
  private readonly seen = new Map<string, Set<string>>();

  /**
   * Handles `raw`, a message as it arrived, unless this device already sent its mid; then says it was taken, once handled,
   * failed or already seen. Without a mid that is a UUID, the message is simply handled.
   */
  async apply(deviceId: string, raw: unknown, handle: () => unknown, took: (mid: string) => void): Promise<void> {
    const mid = isJson(raw) && typeof raw.mid === 'string' && UUID.test(raw.mid) ? raw.mid : null;
    if (!mid) { await handle(); return; }
    let mids = this.seen.get(deviceId);
    if (!mids) {
      mids = new Set();
      this.seen.set(deviceId, mids);
    }
    if (mids.has(mid)) { took(mid); return; }
    // kept before it is handled: a copy that arrives meanwhile is not run beside it
    mids.add(mid);
    if (mids.size > KEPT) mids.delete(mids.values().next().value!);
    try { await handle(); } finally { took(mid); }
  }
}
