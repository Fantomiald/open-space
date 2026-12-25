import type { Driver, Target } from './computer-driver.ts';
import type { Bounds } from './computer-gate.ts';

const SIZE = { width: 1920, height: 1200 };
const MENU_BAR = 40;
/** a window just moved draws itself again before it is looked at */
const DRAWN_MS = 300;
/** a driver that does not answer is ended all the same */
const CLOSE_MS = 3000;
/** past this, the agent goes on with the window where it is */
const PLACE_MS = 5000;

const inside = (area: Bounds, { x, y }: Bounds) => x >= area.x && x < area.x + area.width && y >= area.y && y < area.y + area.height;
const pause = (ms: number) => new Promise<void>((resolve) => { setTimeout(resolve, ms).unref(); });

/**
 * A screen nobody sees, where the window the agent uses is put meanwhile: covered by the user's, some apps stop drawing
 * theirs. It has a driver of its own, so that ending the agent's at once still gives the windows back.
 */
export class Stage {
  private readonly start: () => Promise<Driver>;
  private readonly log: (message: string, error: unknown) => void;
  private readonly taken = new Map<number, { target: Target; bounds: Bounds }>();
  private driver: Promise<Driver> | null = null;
  private lane: Promise<unknown> = Promise.resolve();

  constructor(start: () => Promise<Driver>, log: (message: string, error: unknown) => void) {
    this.start = start;
    this.log = log;
  }

  get empty(): boolean {
    return !this.taken.size;
  }

  /** Puts a window there: whether it moved. One that cannot be moved, or has no place on a screen, stays where it is. */
  place(target: Target): Promise<boolean> {
    return Promise.race([this.move(target), pause(PLACE_MS).then(() => false)]);
  }

  private move(target: Target): Promise<boolean> {
    return this.next('cannot move a window out of the way', async () => {
      const driver = await this.ready();
      const window = (await driver.windows(target.pid)).find((each) => each.id === target.windowId);
      if (!window) return false;
      const screen = await driver.agentScreen();
      if (screen && inside(screen, window.bounds)) return false;
      const area = screen ?? await driver.addAgentScreen(SIZE);
      if (!this.taken.has(target.windowId)) this.taken.set(target.windowId, { target, bounds: window.bounds });
      const width = Math.min(window.bounds.width, area.width), height = Math.min(window.bounds.height, area.height - MENU_BAR);
      await driver.setFrame(target, { x: area.x, y: area.y + MENU_BAR, width, height });
      await pause(DRAWN_MS);
      return true;
    });
  }

  /** Every window back where the user had it, and the screen gone. */
  giveBack(): Promise<boolean> {
    return this.next('cannot give the windows back', async () => {
      const windows = [...this.taken.values()];
      if (!windows.length) return false;
      const driver = await this.ready();
      this.taken.clear();
      for (const { target, bounds } of windows) {
        await driver.setFrame(target, bounds).catch((error) => this.log('cannot give a window back', error));
      }
      await driver.removeAgentScreen();
      return true;
    });
  }

  /** Gives the windows back, then ends its driver. */
  async close(): Promise<void> {
    if (!this.driver) return;
    await Promise.race([this.giveBack(), pause(CLOSE_MS)]);
    const driver = this.driver;
    this.driver = null;
    (await driver?.catch(() => null))?.kill();
  }

  /** One thing at a time: a window is not given back while it is being moved. */
  private next(failure: string, work: () => Promise<boolean>): Promise<boolean> {
    const done = this.lane.then(work).catch((error) => {
      this.log(failure, error);
      return false;
    });
    this.lane = done;
    return done;
  }

  private async ready(): Promise<Driver> {
    if (this.driver && !(await this.driver.catch(() => null))?.alive) this.driver = null;
    this.driver ??= this.start();
    return this.driver;
  }
}
