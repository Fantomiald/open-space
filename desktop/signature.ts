// macOS: whether the server that runs is the program this app was signed with, asked before the app opens a key of the
// vault for it. The Keychain gives its key to the signed app alone; this keeps the app from handing the values on to a
// program put in the server's place. An app signed by a team also wants the program signed by that team; with an ad hoc
// signature there is no team, and the program is only compared with the file the app was sealed with.
import { execFile } from 'node:child_process';

export type Codesign = (args: string[]) => Promise<{ ok: boolean; said: string }>;

const codesign: Codesign = (args) => new Promise((resolve) => {
  // from /, where nobody can leave a file named like a process id
  execFile('/usr/bin/codesign', args, { cwd: '/', timeout: 60_000 }, (error, stdout, stderr) => resolve({ ok: !error, said: `${stdout}${stderr}` }));
});

export async function sealedProgram(bundle: string, program: string, pid: number | undefined, run: Codesign = codesign): Promise<boolean> {
  if (pid === undefined) return false;
  // the app's files are those it was signed with, the program among them
  if (!(await run(['--verify', bundle])).ok) return false;
  // what runs is that very file, not one that stood there while the server was starting
  const hashOf = async (of: string) => /^CDHash=([0-9a-f]+)$/m.exec((await run(['-d', '--verbose=4', of])).said)?.[1];
  const [running, file] = await Promise.all([hashOf(String(pid)), hashOf(program)]);
  if (!running || running !== file || !(await run(['--verify', String(pid)])).ok) return false;
  const team = /^TeamIdentifier=([A-Z0-9]+)$/m.exec((await run(['-d', '--verbose=2', bundle])).said)?.[1];
  return !team || (await run(['--verify', `-R=anchor apple generic and certificate leaf[subject.OU] = "${team}"`, String(pid)])).ok;
}
