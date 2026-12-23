// The HTTP answers under way to linked devices (a browser's live picture, a long video): cut when the device is unlinked,
// where closing its WebSocket would leave them running.
import type { ServerResponse } from 'node:http';

export class DeviceAnswers {
  private readonly open = new Map<string, Set<ServerResponse>>();

  hold(deviceId: string, res: ServerResponse) {
    if (res.closed) return;
    const held = this.open.get(deviceId) ?? new Set();
    this.open.set(deviceId, held.add(res));
    res.once('close', () => {
      held.delete(res);
      if (!held.size && this.open.get(deviceId) === held) this.open.delete(deviceId);
    });
  }

  cut(deviceIds: readonly string[]) {
    for (const id of deviceIds) for (const res of this.open.get(id) ?? []) res.destroy();
  }
}
