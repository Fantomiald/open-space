// A machine to try the remote machines on, without a second computer: `node scripts/machines-lab/run.ts <command>`.
// It needs Docker, and never touches the Tailscale or the Snowkite of this computer.
import { back, cut, down, hasDocker, link, reason, restart, up } from './bench.ts';
import { check } from './check.ts';

const USAGE = `Usage: node scripts/machines-lab/run.ts up|cut|back|restart|down|check
  up       two Linux containers, the machine and a throwaway laptop, linked; prints the laptop's page
  cut      drops the network between them
  back     gives it back
  restart  stops and starts the laptop's server
  down     removes the containers, their network and the folder
  check    all of it in one go (about 5 minutes)`;

const COMMANDS: Record<string, () => Promise<void>> = {
  async up() {
    await up({ withPage: true });
    console.log(`Up and linked. The laptop: ${await link()}`);
  },
  async cut() { await cut(); console.log('Cut.'); },
  async back() { await back(); console.log('Back.'); },
  async restart() { await restart(); console.log(`Started again: ${await link()}`); },
  async down() { await down(); console.log('Down.'); },
  async check() { await check(); console.log('All good.'); },
};

const command = process.argv[2] ?? '';
if (!Object.hasOwn(COMMANDS, command)) {
  console.log(USAGE);
  process.exitCode = 1;
} else if (await hasDocker()) {
  try {
    await COMMANDS[command]!();
  } catch (error) {
    console.error(reason(error));
    process.exitCode = 1;
  }
} else if (command === 'down') {
  // the server here must not stay up because Docker stopped
  await down().catch((error: unknown) => console.log(reason(error)));
} else {
  console.log('The machines lab needs Docker, which does not answer here: nothing was run.');
}
